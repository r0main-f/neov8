//! Lets an application change the audio and MIDI devices of its standalone while it runs. The
//! application creates a [`StandaloneControl`], hands it to
//! [`nih_export_standalone_with_control()`][super::nih_export_standalone_with_control()], and uses
//! it from its editor to list the devices, to see what is running, and to ask for a change.

use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;

use super::backend::list_choices;

/// Rates offered for devices that support a continuous range.
const COMMON_SAMPLE_RATES: [u32; 6] = [44100, 48000, 88200, 96000, 176400, 192000];
/// Used when a device doesn't say what it is running at.
const FALLBACK_SAMPLE_RATE: u32 = 48000;

/// What the standalone plays on and listens to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioMidiSettings {
    /// The output device's name. `None` follows the system's default output.
    pub output_device: Option<String>,
    /// The first channel to play on, counted from zero.
    pub first_channel: u32,
    /// `None` takes the rate the device is running at.
    pub sample_rate: Option<u32>,
    pub period_size: u32,
    /// The MIDI input port's name. `None` connects nothing.
    pub midi_input: Option<String>,
}

impl Default for AudioMidiSettings {
    fn default() -> Self {
        Self {
            output_device: None,
            first_channel: 0,
            sample_rate: None,
            period_size: 256,
            midi_input: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDevice {
    pub name: String,
    pub channels: u32,
    /// In ascending order.
    pub sample_rates: Vec<u32>,
    /// The rate the device is running at.
    pub current_sample_rate: Option<u32>,
    /// The smallest and largest block, if the device tells.
    pub period_range: Option<(u32, u32)>,
}

impl OutputDevice {
    /// Build the list of rates from the ranges a device reports.
    pub(super) fn sample_rates_from_ranges(ranges: impl Iterator<Item = (u32, u32)>) -> Vec<u32> {
        let mut rates = Vec::new();
        for (min, max) in ranges {
            if min == max {
                rates.push(min);
            } else {
                let in_range = COMMON_SAMPLE_RATES.iter().filter(|r| (min..=max).contains(r));
                rates.extend(in_range);
            }
        }
        rates.sort_unstable();
        rates.dedup();

        rates
    }

    /// The block sizes worth offering: powers of two from 32 to 2048 that the device accepts.
    pub fn period_sizes(&self) -> Vec<u32> {
        let (min, max) = self.period_range.unwrap_or((0, u32::MAX));
        (5..=11)
            .map(|n| 1 << n)
            .filter(|p| (min..=max).contains(p))
            .collect()
    }
}

/// The devices and ports that are present.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    pub outputs: Vec<OutputDevice>,
    /// The device behind the system's default output.
    pub default_output: Option<OutputDevice>,
    pub midi_inputs: Vec<String>,
}

impl Choices {
    /// The device these settings play on, if it is present.
    pub fn output(&self, settings: &AudioMidiSettings) -> Option<&OutputDevice> {
        match &settings.output_device {
            Some(name) => self.outputs.iter().find(|d| &d.name == name),
            None => self.default_output.as_ref(),
        }
    }
}

/// What is running at the moment.
#[derive(Debug, Clone, Default)]
pub struct Status {
    /// False while the devices are being switched and when none could be opened.
    pub running: bool,
    /// A change was asked for and isn't done yet.
    pub busy: bool,
    /// The settings in use. The sample rate is always filled in while running.
    pub settings: AudioMidiSettings,
    /// What didn't go as asked, empty if all is well.
    pub message: String,
    pub choices: Choices,
}

type ChangeCallback = dyn Fn(&AudioMidiSettings, &AudioMidiSettings) + Send + Sync;

/// See the [module's][self] documentation.
pub struct StandaloneControl {
    status: Mutex<Status>,
    request: Mutex<Option<AudioMidiSettings>>,
    /// Goes up with every change to `status`.
    generation: AtomicU64,
    /// Set once a backend that can switch devices is in use.
    host: Mutex<Option<cpal::HostId>>,
    refreshing: AtomicBool,
    on_change: Box<ChangeCallback>,
}

impl StandaloneControl {
    /// `on_change` is called with the old and the new settings after a change made through
    /// [`apply()`][Self::apply()] has succeeded, for instance to save them.
    pub fn new(
        initial: AudioMidiSettings,
        on_change: impl Fn(&AudioMidiSettings, &AudioMidiSettings) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            status: Mutex::new(Status {
                settings: initial,
                ..Status::default()
            }),
            request: Mutex::new(None),
            generation: AtomicU64::new(0),
            host: Mutex::new(None),
            refreshing: AtomicBool::new(false),
            on_change: Box::new(on_change),
        })
    }

    /// Whether devices can be switched at all. Not the case for the JACK and dummy backends.
    pub fn is_available(&self) -> bool {
        self.host.lock().is_some()
    }

    pub fn status(&self) -> Status {
        self.status.lock().clone()
    }

    /// A number that changes whenever [`status()`][Self::status()] does.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    /// Switch to other settings. This returns immediately, [`status()`][Self::status()] tells how
    /// it went. If the new settings don't work then the old ones come back.
    pub fn apply(&self, settings: AudioMidiSettings) {
        *self.request.lock() = Some(settings);
        self.update(|status| status.busy = true);
    }

    /// Look for devices and ports again, in the background.
    pub fn refresh(self: &Arc<Self>) {
        let Some(host) = *self.host.lock() else {
            return;
        };
        if self.refreshing.swap(true, Ordering::SeqCst) {
            return;
        }

        let this = self.clone();
        thread::spawn(move || {
            let choices = list_choices(host);
            this.set_choices(choices);
            this.refreshing.store(false, Ordering::SeqCst);
        });
    }

    fn update(&self, f: impl FnOnce(&mut Status)) {
        f(&mut self.status.lock());
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn set_host(&self, host: cpal::HostId) {
        *self.host.lock() = Some(host);
    }

    pub(super) fn set_initial(&self, settings: AudioMidiSettings) {
        self.update(|status| status.settings = settings);
    }

    pub(super) fn set_choices(&self, choices: Choices) {
        if self.status.lock().choices != choices {
            self.update(|status| status.choices = choices);
        }
    }

    pub(super) fn has_request(&self) -> bool {
        self.request.lock().is_some()
    }

    pub(super) fn take_request(&self) -> Option<AudioMidiSettings> {
        self.request.lock().take()
    }

    /// The devices are open. `requested` is what the user asked for, or `None` if this is a fallback
    /// or if the application is starting.
    pub(super) fn set_running(
        &self,
        settings: AudioMidiSettings,
        message: String,
        requested: Option<&AudioMidiSettings>,
    ) {
        let old = self.status.lock().settings.clone();
        self.update(|status| {
            status.running = true;
            status.busy = false;
            status.settings = settings.clone();
            status.message = message;
        });

        if let Some(requested) = requested {
            // Something that was unplugged at the last moment is not a choice to remember
            let mut chosen = settings;
            if chosen.output_device != requested.output_device {
                chosen.output_device = old.output_device.clone();
                chosen.first_channel = old.first_channel;
            }
            if chosen.midi_input != requested.midi_input {
                chosen.midi_input = old.midi_input.clone();
            }
            if chosen != old {
                (self.on_change)(&old, &chosen);
            }
        }
    }

    /// Nothing could be opened.
    pub(super) fn set_stopped(&self, message: String) {
        self.update(|status| {
            status.running = false;
            status.busy = false;
            status.message = message;
        });
    }
}

/// Fit the settings to the devices that are present. Returns settings with the sample rate filled
/// in, and a remark for everything that had to be changed. Fails if there is nothing to play on.
pub(super) fn resolve(
    wanted: &AudioMidiSettings,
    choices: &Choices,
    num_channels: u32,
) -> Result<(AudioMidiSettings, Vec<String>), String> {
    let mut settings = wanted.clone();
    let mut remarks = Vec::new();

    if let (Some(name), None) = (&wanted.output_device, choices.output(wanted)) {
        remarks.push(format!("{name} is not connected, using the system's output"));
        settings.output_device = None;
        settings.first_channel = 0;
    }
    let device = choices
        .output(&settings)
        .ok_or_else(|| String::from("No audio output device found"))?;

    if device.channels < num_channels {
        return Err(format!("{} has fewer than {num_channels} outputs", device.name));
    }
    if settings.first_channel + num_channels > device.channels {
        settings.first_channel = 0;
        remarks.push(format!("{} has only {} outputs", device.name, device.channels));
    }

    let current_rate = device
        .current_sample_rate
        .filter(|rate| device.sample_rates.contains(rate))
        .or_else(|| device.sample_rates.first().copied())
        .unwrap_or(FALLBACK_SAMPLE_RATE);
    if let Some(rate) = settings.sample_rate {
        if !device.sample_rates.contains(&rate) {
            remarks.push(format!("{} does not run at {rate} Hz", device.name));
            settings.sample_rate = None;
        }
    }
    settings.sample_rate.get_or_insert(current_rate);

    if let Some((min, max)) = device.period_range {
        let period_size = settings.period_size.clamp(min, max);
        if period_size != settings.period_size {
            remarks.push(format!(
                "{} does not take a buffer of {} samples",
                device.name, settings.period_size
            ));
            settings.period_size = period_size;
        }
    }

    if let Some(name) = &wanted.midi_input {
        if !choices.midi_inputs.contains(name) {
            remarks.push(format!("MIDI input {name} is not connected"));
            settings.midi_input = None;
        }
    }

    Ok((settings, remarks))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, channels: u32, sample_rates: &[u32], current: u32) -> OutputDevice {
        OutputDevice {
            name: name.into(),
            channels,
            sample_rates: sample_rates.to_vec(),
            current_sample_rate: Some(current),
            period_range: Some((16, 4096)),
        }
    }

    fn choices() -> Choices {
        let speakers = device("Speakers", 2, &[44100, 48000], 48000);
        Choices {
            outputs: vec![speakers.clone(), device("Interface", 10, &[44100, 96000], 44100)],
            default_output: Some(speakers),
            midi_inputs: vec!["Keyboard".into()],
        }
    }

    fn interface() -> AudioMidiSettings {
        AudioMidiSettings {
            output_device: Some("Interface".into()),
            first_channel: 8,
            sample_rate: Some(96000),
            period_size: 128,
            midi_input: Some("Keyboard".into()),
        }
    }

    #[test]
    fn supported_settings_are_kept() {
        assert_eq!(resolve(&interface(), &choices(), 2), Ok((interface(), vec![])));
    }

    #[test]
    fn defaults_follow_the_system_device_and_its_rate() {
        let (settings, remarks) = resolve(&AudioMidiSettings::default(), &choices(), 2).unwrap();
        assert_eq!(settings.output_device, None);
        assert_eq!(settings.sample_rate, Some(48000));
        assert!(remarks.is_empty());
    }

    #[test]
    fn missing_device_and_port_fall_back_with_a_remark() {
        let mut wanted = interface();
        wanted.output_device = Some("Gone".into());
        wanted.midi_input = Some("Gone too".into());
        let (settings, remarks) = resolve(&wanted, &choices(), 2).unwrap();
        assert_eq!(settings.output_device, None);
        assert_eq!(settings.first_channel, 0);
        // 96 kHz was for the interface, the speakers don't have it
        assert_eq!(settings.sample_rate, Some(48000));
        assert_eq!(settings.midi_input, None);
        assert_eq!(remarks.len(), 3, "{remarks:?}");
    }

    #[test]
    fn channels_and_block_size_stay_within_the_device() {
        let mut wanted = interface();
        wanted.first_channel = 9;
        wanted.period_size = 8192;
        let (settings, remarks) = resolve(&wanted, &choices(), 2).unwrap();
        assert_eq!(settings.first_channel, 0);
        assert_eq!(settings.period_size, 4096);
        assert_eq!(remarks.len(), 2, "{remarks:?}");
    }

    #[test]
    fn nothing_to_play_on_is_an_error() {
        assert!(resolve(&AudioMidiSettings::default(), &Choices::default(), 2).is_err());
        let mono = device("Mono", 1, &[48000], 48000);
        let choices = Choices { default_output: Some(mono), ..Choices::default() };
        assert!(resolve(&AudioMidiSettings::default(), &choices, 2).is_err());
    }

    #[test]
    fn rates_come_from_discrete_values_and_ranges() {
        let discrete = [(96000, 96000), (44100, 44100), (44100, 44100)];
        assert_eq!(OutputDevice::sample_rates_from_ranges(discrete.into_iter()), [44100, 96000]);
        let range = [(8000, 96000)];
        assert_eq!(
            OutputDevice::sample_rates_from_ranges(range.into_iter()),
            [44100, 48000, 88200, 96000]
        );
    }

    #[test]
    fn only_requested_changes_are_reported() {
        let changes = Arc::new(Mutex::new(Vec::new()));
        let log = changes.clone();
        let control = StandaloneControl::new(AudioMidiSettings::default(), move |_, new| {
            log.lock().push(new.clone())
        });
        control.set_running(interface(), String::new(), None);
        control.set_running(interface(), String::new(), Some(&interface()));
        assert!(changes.lock().is_empty(), "nothing was changed by the user");

        // The keyboard was unplugged just before the user changed the block size
        let requested = AudioMidiSettings { period_size: 64, ..interface() };
        let actual = AudioMidiSettings { midi_input: None, ..requested.clone() };
        control.set_running(actual, String::new(), Some(&requested));
        assert_eq!(*changes.lock(), [requested]);
    }
}
