//! What CPAL doesn't do on macOS. It opens a device for input to find out what the device supports,
//! which fails for devices without inputs, such as a MacBook's speakers. And it leaves a device at
//! the sample rate it is running at and lets CoreAudio resample. This asks and sets these things
//! directly.

use anyhow::{bail, Result};
use core_foundation::base::TCFType;
use core_foundation::string::{CFString, CFStringRef};
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;
use std::time::{Duration, Instant};

use super::super::control::OutputDevice;

type AudioObjectId = u32;

#[repr(C)]
struct PropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyDataSize(
        object: AudioObjectId,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
    ) -> i32;
    fn AudioObjectGetPropertyData(
        object: AudioObjectId,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn AudioObjectSetPropertyData(
        object: AudioObjectId,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: u32,
        data: *const c_void,
    ) -> i32;
}

const SYSTEM_OBJECT: AudioObjectId = 1;
const GLOBAL: &[u8; 4] = b"glob";
const OUTPUT: &[u8; 4] = b"outp";
const DEVICES: &[u8; 4] = b"dev#";
const DEFAULT_OUTPUT: &[u8; 4] = b"dOut";
const NAME: &[u8; 4] = b"lnam";
const STREAMS: &[u8; 4] = b"stm#";
const STREAM_CONFIGURATION: &[u8; 4] = b"slay";
const NOMINAL_RATE: &[u8; 4] = b"nsrt";
const AVAILABLE_RATES: &[u8; 4] = b"nsr#";
const BUFFER_SIZE_RANGE: &[u8; 4] = b"fsz#";

fn address(selector: &[u8; 4], scope: &[u8; 4]) -> PropertyAddress {
    PropertyAddress {
        selector: u32::from_be_bytes(*selector),
        scope: u32::from_be_bytes(*scope),
        element: 0,
    }
}

/// Read a list of plain values.
///
/// # Safety
///
/// The property must be an array of `T`.
unsafe fn get_array<T: Copy + Default>(
    object: AudioObjectId,
    selector: &[u8; 4],
    scope: &[u8; 4],
) -> Option<Vec<T>> {
    let address = address(selector, scope);
    let mut size = 0;
    if AudioObjectGetPropertyDataSize(object, &address, 0, ptr::null(), &mut size) != 0 {
        return None;
    }
    let mut values = vec![T::default(); size as usize / size_of::<T>()];
    size = (values.len() * size_of::<T>()) as u32;
    let data = values.as_mut_ptr() as *mut c_void;
    if AudioObjectGetPropertyData(object, &address, 0, ptr::null(), &mut size, data) != 0 {
        return None;
    }
    values.truncate(size as usize / size_of::<T>());

    Some(values)
}

/// Read a single plain value.
///
/// # Safety
///
/// `T` must be the property's type.
unsafe fn get<T: Copy + Default>(object: AudioObjectId, selector: &[u8; 4]) -> Option<T> {
    get_array(object, selector, GLOBAL)?.first().copied()
}

fn name(device: AudioObjectId) -> Option<String> {
    // SAFETY: The property is a `CFStringRef` that the caller has to release. A `usize` because
    //         pointers don't have a default value.
    let string = unsafe { get::<usize>(device, NAME) }? as CFStringRef;
    if string.is_null() {
        return None;
    }

    Some(unsafe { CFString::wrap_under_create_rule(string) }.to_string())
}

fn all_devices() -> Vec<AudioObjectId> {
    unsafe { get_array(SYSTEM_OBJECT, DEVICES, GLOBAL) }.unwrap_or_default()
}

fn has_outputs(device: AudioObjectId) -> bool {
    unsafe { get_array::<AudioObjectId>(device, STREAMS, OUTPUT) }.is_some_and(|s| !s.is_empty())
}

fn find_output(wanted: Option<&str>) -> Option<AudioObjectId> {
    match wanted {
        None => unsafe { get(SYSTEM_OBJECT, DEFAULT_OUTPUT) },
        // A headset can be two devices with the same name, one for each direction
        Some(wanted) => all_devices()
            .into_iter()
            .find(|device| name(*device).as_deref() == Some(wanted) && has_outputs(*device)),
    }
}

fn describe(device: AudioObjectId) -> Option<OutputDevice> {
    // An `AudioBufferList`: the number of buffers, padding, and then for every buffer the number of
    // channels, the size in bytes, and a pointer
    let buffers: Vec<u32> = unsafe { get_array(device, STREAM_CONFIGURATION, OUTPUT) }?;
    let num_buffers = *buffers.first()? as usize;
    let channels = buffers.get(2..)?.chunks(4).take(num_buffers).map(|b| b[0]).sum();
    if channels == 0 {
        return None;
    }

    let rates: Vec<[f64; 2]> = unsafe { get_array(device, AVAILABLE_RATES, GLOBAL) }?;
    let period_range = unsafe { get::<[f64; 2]>(device, BUFFER_SIZE_RANGE) };

    Some(OutputDevice {
        name: name(device)?,
        channels,
        sample_rates: OutputDevice::sample_rates_from_ranges(
            rates.iter().map(|[min, max]| (*min as u32, *max as u32)),
        ),
        current_sample_rate: unsafe { get::<f64>(device, NOMINAL_RATE) }.map(|rate| rate as u32),
        period_range: period_range.map(|[min, max]| (min as u32, max as u32)),
    })
}

/// All output devices and the default one.
pub fn outputs() -> (Vec<OutputDevice>, Option<OutputDevice>) {
    let outputs = all_devices().into_iter().filter_map(describe).collect();

    (outputs, output(None))
}

/// The output device with this name, or the default output.
pub fn output(device_name: Option<&str>) -> Option<OutputDevice> {
    find_output(device_name).and_then(describe)
}

/// The position of the output device with this name among all of the system's devices, in the order
/// in which CPAL lists them.
pub fn output_index(device_name: &str) -> Option<usize> {
    let wanted = find_output(Some(device_name))?;
    all_devices().into_iter().position(|device| device == wanted)
}

/// Set the rate of the output device with this name, or of the default output, and wait until the
/// device has switched.
pub fn set_device_sample_rate(device_name: Option<&str>, sample_rate: u32) -> Result<()> {
    let Some(device) = find_output(device_name) else {
        bail!("the device was not found");
    };
    let rate = f64::from(sample_rate);
    let current_rate = || unsafe { get::<f64>(device, NOMINAL_RATE) };
    if current_rate() == Some(rate) {
        return Ok(());
    }

    let status = unsafe {
        AudioObjectSetPropertyData(
            device,
            &address(NOMINAL_RATE, GLOBAL),
            0,
            ptr::null(),
            size_of::<f64>() as u32,
            &rate as *const f64 as *const c_void,
        )
    };
    if status != 0 {
        bail!("CoreAudio error {status}");
    }

    let start = Instant::now();
    while current_rate() != Some(rate) {
        if start.elapsed() > Duration::from_secs(2) {
            bail!("the device did not switch");
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    Ok(())
}
