# A surround output gets a stereo stream

## What was wrong

On Windows with a Logitech G633 whose G HUB Surround Sound was on, Quill's
sound (videos and music alike) was broken, while every other app on the same
PC sounded normal through the same headset and settings. The bug was found on
that headset, but the fix is not device-specific: any output whose default
configuration has more than two channels (surround headsets, 5.1/7.1 speakers)
takes the same path.

## Cause

With Surround Sound on, Windows lists the G633 as an 8-channel (7.1) output
at 44.1 kHz. `src/ui/audio/output.rs` opened the default device in its
default configuration and made the app mixer with that layout, so the mixer
had 8 channels. `rodio`'s `ChannelCountConverter` upmixes a stereo source to
8 channels by filling only the first two channels and writing zeros to the
rest, so the headset's Dolby processing got a 7.1 signal with a silent
center, LFE and four surrounds. Every source (videos, music, voice notes,
notifications) goes through that one mixer.

## Fix

`open_device` in `src/ui/audio/output_open.rs` asks for a 2-channel stream when the
device's default configuration has more than two channels; rate and sample
format stay the device's own. cpal's WASAPI output already uses
`AUTOCONVERTPCM`, so Windows upmixes stereo to the device's own 7.1 layout
and the driver processes it like any other app's stereo. If the 2-channel
stream fails to open, it falls back to the device's default layout. The app
mixer is still made from the first opened stream's layout, so with a stereo
stream it is a stereo mixer and nothing else changes.

The stereo attempt always uses `open_stream()` so a refusal goes straight to
the default-layout retry; only that retry may use `open_sink_or_fallback()`
(other supported configurations) when `fallback` is set, so the supported
configurations are never scanned twice. `open_attempts` holds that sequence
and has its own test.

## Alternatives

- Fill the surround channels in Quill's own mixer: needs a
  channel-layout-aware mixer, more code, and second-guesses the driver's
  surround mode.
- Change `rodio`'s upmix upstream: not ours, and every other non-stereo
  layout would still need an answer here.
- Keep the 8-channel stream and resample to 48 kHz: does not touch the six
  silent channels.

## Verified

- `cargo test --features demo-capture --bin quill -- ui::audio`: 104 passed,
  including `a_surround_output_is_opened_as_stereo` and
  `a_surround_open_tries_stereo_first_without_the_fallback_scan`.
- On the G633 (8 channels, 44.1 kHz, Windows): `open_device` on the real
  default device opened a 2-channel, 44.1 kHz, F32 stream (the default
  configuration is 8-channel). A 44.1 kHz stereo clip played through the old
  path (8-channel app mixer on the 8-channel device) sounded broken; the same
  clip through the 2-channel stream on the same device sounded normal to the
  listener. The A/B listen used the same `rodio`/`cpal` versions in a
  stand-alone harness.
- A debug build of Quill, run against a copy of the tester's account, played
  a 44.1 kHz video, a 48 kHz video and music on the G633 with normal sound;
  the listener reported a substantial improvement over the installed build.
- Not verified in CI: CI runners have no audio device; the audio tests use
  the `Gate` stand-in.
