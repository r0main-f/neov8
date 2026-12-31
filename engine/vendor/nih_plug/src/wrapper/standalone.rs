//! A standalone plugin target that directly connects to the system's audio and MIDI ports instead
//! of relying on a plugin host. This is mostly useful for quickly testing GUI changes.

use clap::parser::ValueSource;
use clap::{ArgMatches, CommandFactory, FromArgMatches};
use std::sync::Arc;

pub use self::control::StandaloneControl;
use self::backend::Backend;
use self::config::WrapperConfig;
use self::wrapper::{Wrapper, WrapperError};
use super::util::setup_logger;
use crate::prelude::Plugin;

mod backend;
mod config;
pub mod control;
mod context;
mod wrapper;

/// Open an NIH-plug plugin as a standalone application. If the plugin has an editor, this will open
/// the editor and block until the editor is closed. Otherwise this will block until SIGINT is
/// received. This is mainly useful for quickly testing plugin GUIs. In order to use this, you will
/// first need to make your plugin's main struct `pub` and expose a `lib` artifact in addition to
/// your plugin's `cdylib`:
///
/// ```toml
/// # Cargo.toml
///
/// [lib]
/// # The `lib` artifact is needed for the standalone target
/// crate-type = ["cdylib", "lib"]
/// ```
///
/// You can then create a `src/main.rs` file that calls this function:
///
/// ```ignore
/// // src/main.rs
///
/// use nih_plug::prelude::*;
///
/// use plugin_name::PluginName;
///
/// fn main() {
///     nih_export_standalone::<PluginName>();
/// }
/// ```
///
/// By default this will connect to the 'default' audio and MIDI ports. Use the command line options
/// to change this. `--help` lists all available options.
///
/// If the wrapped plugin fails to initialize or throws an error during audio processing, then this
/// function will return `false`.
pub fn nih_export_standalone<P: Plugin>() -> bool {
    // TODO: If the backend fails to initialize then the standalones will exit normally instead of
    //       with an error code. This should probably be changed.
    nih_export_standalone_with_args::<P, _>(std::env::args())
}

/// The same as [`nih_export_standalone()`], but with the arguments taken from an iterator instead
/// of using [`std::env::args()`].
pub fn nih_export_standalone_with_args<P: Plugin, Args: IntoIterator<Item = String>>(
    args: Args,
) -> bool {
    setup_logger();

    let (config, _) = parse_args::<P>(args);
    run_config::<P>(config)
}

/// The same as [`nih_export_standalone_with_args()`], but the application can switch to other audio
/// and MIDI devices while it is running, and doesn't exit when a device is missing. The control's
/// initial settings are used unless the arguments say otherwise. Only the ALSA, CoreAudio and
/// WASAPI backends support this, [`StandaloneControl::is_available()`] tells if one is in use.
pub fn nih_export_standalone_with_control<P: Plugin, Args: IntoIterator<Item = String>>(
    args: Args,
    control: Arc<StandaloneControl>,
) -> bool {
    setup_logger();

    let (config, matches) = parse_args::<P>(args);
    let host_id = match config.backend {
        #[cfg(target_os = "linux")]
        config::BackendType::Alsa => cpal::HostId::Alsa,
        #[cfg(target_os = "macos")]
        config::BackendType::CoreAudio => cpal::HostId::CoreAudio,
        #[cfg(target_os = "windows")]
        config::BackendType::Wasapi => cpal::HostId::Wasapi,
        _ => return run_config::<P>(config),
    };

    // Empty names list what is available
    let is_empty = |name: &Option<String>| name.as_deref() == Some("");
    if is_empty(&config.output_device) || is_empty(&config.midi_input) {
        return run_config::<P>(config);
    }

    let given = |id: &str| matches.value_source(id) == Some(ValueSource::CommandLine);
    let mut settings = control.status().settings;
    if given("output_device") {
        settings.output_device = config.output_device.clone();
        settings.first_channel = 0;
    }
    if given("output_channel") {
        settings.first_channel = config.output_channel - 1;
    }
    if given("sample_rate") {
        settings.sample_rate = Some(config.sample_rate as u32);
    }
    if given("period_size") {
        settings.period_size = config.period_size;
    }
    if given("midi_input") {
        settings.midi_input = config.midi_input.clone();
    }
    control.set_initial(settings.clone());
    control.set_host(host_id);
    control.refresh();

    // The devices are opened on the audio thread, but the plugin should start out with the right
    // sample rate
    let backend = backend::CpalMidir::new_unconfigured::<P>(config.clone(), host_id);
    let config = backend.fit_config(&settings).map_or(config, |(c, _, _)| c);

    run_wrapper_with_control::<P, _>(backend, config, Some(control))
}

fn parse_args<P: Plugin>(args: impl IntoIterator<Item = String>) -> (WrapperConfig, ArgMatches) {
    // Instead of parsing this directly, we need to take a bit of a roundabout approach to get the
    // plugin's name and vendor in here since they'd otherwise be taken from NIH-plug's own
    // `Cargo.toml` file.
    let matches = WrapperConfig::command()
        .name(P::NAME)
        .author(P::VENDOR)
        .get_matches_from(args);
    let config = WrapperConfig::from_arg_matches(&matches).unwrap_or_else(|err| err.exit());

    (config, matches)
}

fn run_config<P: Plugin>(config: WrapperConfig) -> bool {
    match config.backend {
        config::BackendType::Auto => {
            let result = backend::Jack::new::<P>(config.clone()).map(|backend| {
                nih_log!("Using the JACK backend");
                run_wrapper::<P, _>(backend, config.clone())
            });

            #[cfg(target_os = "linux")]
            let result = result.or_else(|_| {
                match backend::CpalMidir::new::<P>(config.clone(), cpal::HostId::Alsa) {
                    Ok(backend) => {
                        nih_log!("Using the ALSA backend");
                        Ok(run_wrapper::<P, _>(backend, config.clone()))
                    }
                    Err(err) => {
                        nih_error!(
                            "Could not initialize either the JACK or the ALSA backends, falling \
                             back to the dummy audio backend: {err:#}"
                        );
                        Err(())
                    }
                }
            });
            #[cfg(target_os = "macos")]
            let result = result.or_else(|_| {
                match backend::CpalMidir::new::<P>(config.clone(), cpal::HostId::CoreAudio) {
                    Ok(backend) => {
                        nih_log!("Using the CoreAudio backend");
                        Ok(run_wrapper::<P, _>(backend, config.clone()))
                    }
                    Err(err) => {
                        nih_error!(
                            "Could not initialize either the JACK or the CoreAudio backends, \
                             falling back to the dummy audio backend: {err:#}"
                        );
                        Err(())
                    }
                }
            });
            #[cfg(target_os = "windows")]
            let result = result.or_else(|_| {
                match backend::CpalMidir::new::<P>(config.clone(), cpal::HostId::Wasapi) {
                    Ok(backend) => {
                        nih_log!("Using the WASAPI backend");
                        Ok(run_wrapper::<P, _>(backend, config.clone()))
                    }
                    Err(err) => {
                        nih_error!(
                            "Could not initialize either the JACK or the WASAPI backends, falling \
                             back to the dummy audio backend: {err:#}"
                        );
                        Err(())
                    }
                }
            });

            result.unwrap_or_else(|_| {
                nih_error!("Falling back to the dummy audio backend, audio and MIDI will not work");
                run_wrapper::<P, _>(backend::Dummy::new::<P>(config.clone()), config)
            })
        }
        config::BackendType::Jack => match backend::Jack::new::<P>(config.clone()) {
            Ok(backend) => run_wrapper::<P, _>(backend, config),
            Err(err) => {
                nih_error!("Could not initialize the JACK backend: {:#}", err);
                false
            }
        },
        #[cfg(target_os = "linux")]
        config::BackendType::Alsa => {
            match backend::CpalMidir::new::<P>(config.clone(), cpal::HostId::Alsa) {
                Ok(backend) => run_wrapper::<P, _>(backend, config),
                Err(err) => {
                    nih_error!("Could not initialize the ALSA backend: {:#}", err);
                    false
                }
            }
        }
        #[cfg(target_os = "macos")]
        config::BackendType::CoreAudio => {
            match backend::CpalMidir::new::<P>(config.clone(), cpal::HostId::CoreAudio) {
                Ok(backend) => run_wrapper::<P, _>(backend, config),
                Err(err) => {
                    nih_error!("Could not initialize the CoreAudio backend: {:#}", err);
                    false
                }
            }
        }
        #[cfg(target_os = "windows")]
        config::BackendType::Wasapi => {
            match backend::CpalMidir::new::<P>(config.clone(), cpal::HostId::Wasapi) {
                Ok(backend) => run_wrapper::<P, _>(backend, config),
                Err(err) => {
                    nih_error!("Could not initialize the WASAPI backend: {:#}", err);
                    false
                }
            }
        }
        config::BackendType::Dummy => {
            run_wrapper::<P, _>(backend::Dummy::new::<P>(config.clone()), config)
        }
    }
}

fn run_wrapper<P: Plugin, B: Backend<P>>(backend: B, config: WrapperConfig) -> bool {
    run_wrapper_with_control::<P, B>(backend, config, None)
}

fn run_wrapper_with_control<P: Plugin, B: Backend<P>>(
    backend: B,
    config: WrapperConfig,
    control: Option<Arc<StandaloneControl>>,
) -> bool {
    let wrapper = match Wrapper::<P, _>::new(backend, config, control) {
        Ok(wrapper) => wrapper,
        Err(err) => {
            print_error(err);
            return false;
        }
    };

    // TODO: Add a repl while the application is running to interact with parameters
    match wrapper.run() {
        Ok(()) => true,
        Err(err) => {
            print_error(err);
            false
        }
    }
}

fn print_error(error: WrapperError) {
    match error {
        WrapperError::InitializationFailed => {
            nih_error!("The plugin failed to initialize");
        }
    }
}
