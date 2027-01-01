//! A sound file as the speech models take it: mono, 16 kHz, 16 bits.
#![deny(clippy::indexing_slicing)]

use super::open_decoded;
use quill::dictation::SAMPLE_RATE;
use quill::dictation::transcript::NoText;
use quill::resample::Resampler;
use rodio::Source;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// As long as Telegram Desktop reads (`kMaxSamples`, 300 MiB of its floats);
/// half of that in memory here.
const MAX_SAMPLES: usize = 300 * 1024 * 1024 / 4;
/// A message this long is not read at all.
pub(in crate::ui) const MAX_SPEECH_SECONDS: usize = MAX_SAMPLES / SAMPLE_RATE as usize;
/// Samples mixed down at once: how soon a stop is noticed.
const CHUNK: usize = 9_600;

pub(in crate::ui) fn speech_samples(path: &Path, stop: &AtomicBool) -> Result<Vec<i16>, NoText> {
    speech_samples_within(path, stop, MAX_SAMPLES)
}

fn speech_samples_within(path: &Path, stop: &AtomicBool, max: usize) -> Result<Vec<i16>, NoText> {
    if !path.is_file() {
        return Err(NoText::NoFile);
    }
    let mut source = open_decoded(path, stop).map_err(|_| NoText::Broken)?;
    let channels = usize::from(source.channels().get());
    let mut resampler = Resampler::new(source.sample_rate().get(), SAMPLE_RATE);
    let (mut mono, mut ready) = (Vec::with_capacity(CHUNK), Vec::new());
    let mut out: Vec<i16> = Vec::new();
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(NoText::Broken);
        }
        mono.clear();
        while mono.len() < CHUNK {
            let (mut sum, mut got) = (0.0_f32, 0_usize);
            for sample in source.by_ref().take(channels) {
                sum += sample;
                got += 1;
            }
            if got == 0 {
                break;
            }
            mono.push(sum / got as f32);
        }
        if mono.is_empty() {
            break;
        }
        ready.clear();
        resampler.process(&mono, &mut ready);
        if out.len() + ready.len() > max {
            return Err(NoText::TooLong);
        }
        out.extend(
            ready
                .iter()
                .map(|sample| (sample.clamp(-1.0, 1.0) * 32_767.0) as i16),
        );
    }
    if out.is_empty() {
        return Err(NoText::Broken);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone-440hz.opus.ogg")
    }

    fn read(path: &Path, max: usize) -> Result<usize, NoText> {
        speech_samples_within(path, &AtomicBool::new(false), max).map(|samples| samples.len())
    }

    #[test]
    fn a_voice_message_is_read_as_the_models_take_it() {
        let samples = read(&fixture(), MAX_SAMPLES).unwrap();
        let seconds = samples as f32 / SAMPLE_RATE as f32;
        assert!((0.6 - seconds).abs() < 0.1, "{seconds}");
    }

    #[test]
    fn what_cannot_be_read_says_why() {
        assert_eq!(read(&fixture(), 1_000), Err(NoText::TooLong));
        assert_eq!(
            read(Path::new("/nowhere/voice.ogg"), MAX_SAMPLES),
            Err(NoText::NoFile)
        );
        let text = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert_eq!(read(&text, MAX_SAMPLES), Err(NoText::Broken));
        let stopped = AtomicBool::new(true);
        assert!(speech_samples(&fixture(), &stopped).is_err());
    }
}
