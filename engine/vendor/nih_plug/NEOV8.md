# nih_plug (NeoV8 copy)

A copy of the `nih_plug` and `nih_plug_derive` crates from nih-plug at commit
de421011f41a6d10fc8c7a6084e4f4dee0143683 (ISC licence, `LICENSE`). `Cargo.toml` drops the upstream workspace and
profile sections. Changes:

* `src/wrapper/standalone/backend/cpal.rs`: upstream only opens an output device that offers exactly the plugin's
  channel count. Multichannel interfaces (a Universal Audio Apollo on CoreAudio shows up as one 10-channel device)
  were refused and the app quit at start. This copy takes the closest configuration with at least that many
  channels, plays on two of them (`--output-channel`, the first ones by default) and keeps the others silent.
* Same file: all MIDI events waiting in the queue are read in every block. Upstream reads one per block, so the
  notes of a chord came out one block apart. Blocks larger than the configured size are split up instead of
  ending in a panic.
* `src/wrapper/standalone/control.rs` (new) and `nih_export_standalone_with_control()`: the application can list the
  devices and switch the output, channels, sample rate, block size and MIDI input while it runs. `wrapper.rs` stops
  and reopens the backend, goes back to the old settings if the new ones fail, and moves to the system's output if
  the device goes away. Backends return errors instead of panicking.
* `src/wrapper/standalone/backend/coreaudio.rs` (new): asks CoreAudio directly what a device supports. CPAL opens it
  for input to find out, which fails for outputs without inputs (a MacBook's speakers): they could not be used. It
  also sets the device's own sample rate, which CPAL leaves alone.
* `src/wrapper/clap/wrapper.rs`: after loading a state the CLAP wrapper asks the host to rescan the parameter
  values. Without it the Audio Unit (`tools/au`) kept showing the defaults to the host after a project was reopened.
* `src/wrapper/vst3/`: `request_resize()` returns the host's answer when called on the main thread. Upstream always
  reported success (and panicked in debug builds), so the editor resized itself in a window that had not changed.
