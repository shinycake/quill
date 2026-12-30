//! Opening the system's output device for [`super::output`]: which device,
//! in which layout (a surround one as stereo), and what its stream's errors
//! do. See `docs/decisions/surround-output-stereo.md`.
#![deny(clippy::indexing_slicing)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use quill::advanced::debug_mode::debug_log;
use quill::cpal_stream::StreamErrors;
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::{ChannelCount, CpalError, DeviceSinkBuilder, DeviceSinkError, MixerDeviceSink};

/// rodio's own callback prints every error to stderr, xruns and reroutes
/// included. This one logs through Quill's debug log, rate-limited, and
/// marks the output stale when the stream ended.
pub(super) fn output_error_callback(
    stale: Arc<AtomicBool>,
) -> impl FnMut(CpalError) + Send + Clone + 'static {
    let mut errors = StreamErrors::new("output");
    move |err| {
        if errors.check(err).is_some() {
            stale.store(true, Ordering::Relaxed);
        }
    }
}

/// `DeviceSinkBuilder::open_default_sink` with `on_error` in place of
/// rodio's printing callback: the default device first, then any other
/// output that is not the null device.
pub(super) fn open_default_output<E>(on_error: E) -> Result<MixerDeviceSink, DeviceSinkError>
where
    E: FnMut(CpalError) + Send + Clone + 'static,
{
    let host = rodio::cpal::default_host();
    host.default_output_device()
        .ok_or(DeviceSinkError::NoDevice)
        .and_then(|device| open_device(device, &on_error, false))
        .or_else(|first| {
            let devices = match host.output_devices() {
                Ok(devices) => devices,
                Err(err) => {
                    debug_log(&format!("audio: output: can't list output devices: {err}"));
                    return Err(first);
                }
            };
            devices
                .filter(|device| {
                    device
                        .description()
                        .is_ok_and(|desc| desc.driver().is_some_and(|driver| driver != "null"))
                })
                .find_map(|device| open_device(device, &on_error, true).ok())
                .ok_or(first)
        })
}

/// Open `device` in its default configuration, or as stereo on a surround
/// device (>2 channels) so the OS and driver upmix it; `fallback` allows other configs.
fn open_device<E>(
    device: rodio::cpal::Device,
    on_error: &E,
    fallback: bool,
) -> Result<MixerDeviceSink, DeviceSinkError>
where
    E: FnMut(CpalError) + Send + Clone + 'static,
{
    let stereo = device
        .default_output_config()
        .ok()
        .and_then(|config| stereo_on_surround(config.channels()));
    let open = |channels: Option<ChannelCount>, with_fallback: bool| {
        let mut builder = DeviceSinkBuilder::from_device(device.clone())?;
        if let Some(channels) = channels {
            builder = builder.with_channels(channels);
        }
        let builder = builder.with_error_callback(on_error.clone());
        if with_fallback {
            builder.open_sink_or_fallback()
        } else {
            builder.open_stream()
        }
    };
    open_attempts(stereo, fallback, open)
}

/// The opens `open_device` tries: stereo without the fallback scan, then default.
fn open_attempts<T, E>(
    stereo: Option<ChannelCount>,
    fallback: bool,
    mut open: impl FnMut(Option<ChannelCount>, bool) -> Result<T, E>,
) -> Result<T, E> {
    match stereo {
        Some(channels) => open(Some(channels), false).or_else(|_| open(None, fallback)),
        None => open(None, fallback),
    }
}

/// Stereo for a device whose default layout is surround; `None` keeps it.
fn stereo_on_surround(default_channels: u16) -> Option<ChannelCount> {
    let surround = default_channels > 2;
    surround.then_some(2).and_then(ChannelCount::new)
}

#[cfg(test)]
mod tests {
    use super::{open_attempts, stereo_on_surround};
    use rodio::ChannelCount;

    /// A surround output (more than two channels) is opened as stereo so the
    /// OS and the driver upmix it; stereo and mono layouts stay as they are.
    #[test]
    fn a_surround_output_is_opened_as_stereo() {
        let stereo = ChannelCount::new(2);
        assert_eq!(stereo_on_surround(8), stereo);
        assert_eq!(stereo_on_surround(6), stereo);
        assert_eq!(stereo_on_surround(2), None);
        assert_eq!(stereo_on_surround(1), None);
    }

    /// The stereo attempt never uses the supported-config scan; only the
    /// default-layout retry does, and only when the caller asked for fallback.
    #[test]
    fn a_surround_open_tries_stereo_first_without_the_fallback_scan() {
        let stereo = ChannelCount::new(2);
        let run = |stereo, fallback, stereo_fails: bool| {
            let mut attempts = Vec::new();
            let result = open_attempts(stereo, fallback, |channels, with_fallback| {
                attempts.push((channels, with_fallback));
                if stereo_fails && channels.is_some() {
                    Err("stereo refused")
                } else {
                    Ok(())
                }
            });
            (attempts, result)
        };
        // Stereo opens: one attempt, no fallback scan.
        assert_eq!(run(stereo, true, false), (vec![(stereo, false)], Ok(())));
        // Stereo refused: the default layout is retried with the caller's flag.
        assert_eq!(
            run(stereo, true, true),
            (vec![(stereo, false), (None, true)], Ok(()))
        );
        assert_eq!(
            run(stereo, false, true),
            (vec![(stereo, false), (None, false)], Ok(()))
        );
        // A stereo device is opened straight away with the caller's flag.
        assert_eq!(run(None, true, false), (vec![(None, true)], Ok(())));
        // Both failing stops after the two attempts and keeps the error.
        let mut attempts = Vec::new();
        let failed: Result<(), &str> = open_attempts(stereo, true, |channels, with_fallback| {
            attempts.push((channels, with_fallback));
            Err("refused")
        });
        assert_eq!(failed, Err("refused"));
        assert_eq!(attempts, [(stereo, false), (None, true)]);
    }
}
