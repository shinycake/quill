//! What a speech model's file makes the library allocate, read from its
//! header before the library sees it.
//!
//! The library checks every shape against the file, so a damaged file is an
//! error and no crash, but some of its tables grow faster than the file: the
//! joiner's output rows are copied once per language, 4-bit weights may
//! become floats, and a stream keeps `left_context` rows for every layer. The
//! buffers it works in are as wide as a layer's rows and as long as the speech
//! decoded at once, or its square for every attention head. Each has a limit
//! here, with room above every published model.
#![deny(clippy::indexing_slicing)]

use std::io::{Read, Seek};

/// Weights of all tensors. The largest published model (zh) has 76 million;
/// as floats the limit is 600 MB.
const MAX_WEIGHTS: u64 = 150_000_000;
/// Weights of the joiner's output rows after they are copied for each
/// language: 13 million in the largest (nl-sv-no-da-is-af).
const MAX_COPIED: u64 = 64_000_000;
/// Numbers a stream remembers of the audio before: at most 11 million
/// (en-es-it-pt).
const MAX_STATE: u64 = 64_000_000;
/// Rows of a tensor, except the two with one for every word piece: 2,048 in
/// the largest (zh, `decoder.lstm.weight_ih_l0`). A layer answers each frame,
/// and up to 4,500 frames at once (`worker::LONGEST_OPEN`), with a row of as
/// many numbers.
const MAX_ROWS: u64 = 3_072;
/// What a row takes in: 7,936 in the largest (zh).
const MAX_COLUMNS: u64 = 12_288;
/// Weights of one tensor, of which loading holds up to three copies: 7.4
/// million in the largest (zh).
const MAX_TENSOR: u64 = 16_000_000;
/// Attention heads where the encoder runs at full rate, 50 frames a second;
/// half the rate has a quarter of the table, so four times as many. Published
/// models have 4, and 8 at an eighth of the rate.
const MAX_HEADS: u64 = 6;
/// Stacks of layers the library reads, at most.
const STACKS: usize = 16;
/// 12 in the largest (ar). The library compares every language's letters
/// with every other's.
const MAX_LANGUAGES: u64 = 64;
/// Frames of left context and of a chunk: 128 and 32.
const MAX_LEFT: u64 = 512;
const MAX_CHUNK: u64 = 128;
/// Settings, tensors and word pieces, each: 14,368 pieces in the largest.
const MAX_ENTRIES: u32 = 65_536;
/// Bytes of the text settings: 10,275 in the largest (zh).
const MAX_TEXT: u64 = 262_144;

/// A file the library must not be given, and why.
pub type Refused = &'static str;

const SHORT: Refused = "it ends too early";
const LARGE: Refused = "it asks for more memory than any model needs";
const SETTING: Refused = "a setting is missing or out of range";

struct Reader<R> {
    file: R,
    at: u64,
    length: u64,
}

impl<R: Read + Seek> Reader<R> {
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], Refused> {
        let mut bytes = [0; N];
        self.file.read_exact(&mut bytes).map_err(|_| SHORT)?;
        self.at += N as u64;
        Ok(bytes)
    }

    fn u32(&mut self) -> Result<u32, Refused> {
        self.bytes().map(u32::from_le_bytes)
    }

    /// How many entries follow.
    fn count(&mut self) -> Result<u32, Refused> {
        let count = self.u32()?;
        if count > MAX_ENTRIES {
            return Err(LARGE);
        }
        Ok(count)
    }

    fn text(&mut self) -> Result<String, Refused> {
        let length = u16::from_le_bytes(self.bytes()?);
        let mut text = vec![0; usize::from(length)];
        self.file.read_exact(&mut text).map_err(|_| SHORT)?;
        self.at += u64::from(length);
        String::from_utf8(text).map_err(|_| "a name is no text")
    }

    fn skip(&mut self, bytes: u64) -> Result<(), Refused> {
        let end = self.at.checked_add(bytes).ok_or(LARGE)?;
        if end > self.length {
            return Err(SHORT);
        }
        let bytes = i64::try_from(bytes).map_err(|_| LARGE)?;
        self.file.seek_relative(bytes).map_err(|_| SHORT)?;
        self.at = end;
        Ok(())
    }

    fn align(&mut self) -> Result<(), Refused> {
        self.skip((4 - self.at % 4) % 4)
    }

    /// Read `count` numbers of `N` bytes, all of which must be finite: the
    /// library runs with what is not one.
    fn finite<const N: usize>(
        &mut self,
        mut count: u64,
        finite: fn([u8; N]) -> bool,
    ) -> Result<(), Refused> {
        let bytes = count.checked_mul(N as u64).ok_or(LARGE)?;
        if self
            .at
            .checked_add(bytes)
            .is_none_or(|end| end > self.length)
        {
            return Err(SHORT);
        }
        let mut buffer = vec![0; N * 16_384];
        while count > 0 {
            let now = count.min(16_384);
            let part = buffer.get_mut(..now as usize * N).ok_or(SHORT)?;
            self.file.read_exact(part).map_err(|_| SHORT)?;
            self.at += now * N as u64;
            if !part.as_chunks::<N>().0.iter().all(|one| finite(*one)) {
                return Err("a weight is no number");
            }
            count -= now;
        }
        Ok(())
    }
}

fn is_f32_finite(bytes: [u8; 4]) -> bool {
    f32::from_le_bytes(bytes).is_finite()
}

/// Half precision: all exponent bits set is infinity or no number.
fn is_f16_finite(bytes: [u8; 2]) -> bool {
    u16::from_le_bytes(bytes) & 0x7c00 != 0x7c00
}

/// The settings the limits depend on.
#[derive(Default)]
struct Settings {
    languages: Option<u64>,
    shared: Option<u64>,
    own: Option<u64>,
    left: Option<u64>,
    chunk: Option<u64>,
    /// For every stack.
    heads: [Option<u64>; STACKS],
    slower: [Option<u64>; STACKS],
}

impl Settings {
    fn take(&mut self, name: &str, value: i32) {
        let to = match name {
            "n_langs" => &mut self.languages,
            "shared" => &mut self.shared,
            "lang_size" => &mut self.own,
            "left_context" => &mut self.left,
            "chunk" => &mut self.chunk,
            _ => {
                let Some((kind, stack)) = name.rsplit_once('.') else {
                    return;
                };
                let all = match kind {
                    "num_heads" => &mut self.heads,
                    "downsampling_factor" => &mut self.slower,
                    _ => return,
                };
                let at = stack.parse::<usize>().ok();
                let Some(to) = at.and_then(|at| all.get_mut(at)) else {
                    return;
                };
                to
            }
        };
        // A negative one is refused below as a missing one is.
        *to = u64::try_from(value).ok();
    }

    /// Whether every stack's attention is within [`MAX_HEADS`]. What is
    /// missing the library refuses itself.
    fn heads_fit(&self) -> bool {
        self.heads.iter().zip(&self.slower).all(|(heads, slower)| {
            let slower = slower.unwrap_or(1).clamp(1, 64);
            heads.is_none_or(|heads| heads <= MAX_HEADS * slower * slower)
        })
    }
}

/// Go through the `.tzf` file (TZF1 to TZF7) without keeping its weights.
pub fn check(file: impl Read + Seek, length: u64) -> Result<(), Refused> {
    let mut file = Reader {
        file,
        at: 0,
        length,
    };
    let (integers, texts) = match &file.bytes()? {
        b"TZF1" => (false, false),
        b"TZF2" => (true, false),
        b"TZF3" | b"TZF4" | b"TZF5" | b"TZF6" | b"TZF7" => (true, true),
        _ => return Err("it is no speech model"),
    };
    let mut settings = Settings::default();
    for _ in 0..file.count()? {
        let name = file.text()?;
        let value = i32::from_le_bytes(file.bytes()?);
        settings.take(&name, value);
    }
    let limited = |value: Option<u64>, most: u64| value.filter(|v| *v <= most).ok_or(SETTING);
    let languages = limited(settings.languages, MAX_LANGUAGES)?;
    let left = limited(settings.left, MAX_LEFT)?;
    limited(settings.chunk, MAX_CHUNK)?;
    let shared = limited(settings.shared, u64::from(MAX_ENTRIES))?;
    let own = limited(settings.own, u64::from(MAX_ENTRIES))?;
    if !settings.heads_fit() {
        return Err(LARGE);
    }
    if texts {
        let mut total = 0;
        for _ in 0..file.count()? {
            total += (file.text()?.len() + file.text()?.len()) as u64;
            if total > MAX_TEXT {
                return Err(LARGE);
            }
        }
    }
    // The shared rows and the first language's own for each, and each
    // further one's own: at most 64 * 196,608.
    let rows = languages * (shared + 2 * own);
    let (mut weights, mut kept) = (0_u64, 0_u64);
    for _ in 0..file.count()? {
        let name = file.text()?;
        let integer = integers && file.bytes::<1>()? == [1];
        let [rank] = file.bytes::<1>()?;
        let mut dimensions = Vec::with_capacity(usize::from(rank));
        for _ in 0..rank {
            dimensions.push(u64::from(file.u32()?));
        }
        let first = dimensions.first().copied().unwrap_or(1);
        let each = dimensions
            .iter()
            .skip(1)
            .try_fold(1_u64, |all, one| all.checked_mul(*one))
            .ok_or(LARGE)?;
        let pieces = rank < 2
            || matches!(
                name.as_str(),
                "joiner.output_linear.weight" | "decoder.embedding.weight"
            );
        let most = if pieces {
            u64::from(MAX_ENTRIES)
        } else {
            MAX_ROWS
        };
        if first > most || each > MAX_COLUMNS {
            return Err(LARGE);
        }
        let held = if integer {
            weights_of_integers(&mut file, first, each)?
        } else {
            let count = first.checked_mul(each).ok_or(LARGE)?;
            file.align()?;
            file.finite(count, is_f32_finite)?;
            count
        };
        weights = weights.saturating_add(held);
        if name == "joiner.output_linear.weight" && rows.saturating_mul(each) > MAX_COPIED {
            return Err(LARGE);
        }
        if name.ends_with("in_proj.weight") {
            kept = kept.saturating_add(first);
        }
        if held > MAX_TENSOR || weights > MAX_WEIGHTS || kept.saturating_mul(left) > MAX_STATE {
            return Err(LARGE);
        }
    }
    file.count().map(|_| ())
}

/// Skip the codes of an integer tensor and read its scales. How many weights
/// it holds, its rows filled up to whole groups.
fn weights_of_integers<R: Read + Seek>(
    file: &mut Reader<R>,
    rows: u64,
    each: u64,
) -> Result<u64, Refused> {
    let [bits] = file.bytes::<1>()?;
    let group = u64::from(file.u32()?);
    let [half] = file.bytes::<1>()?;
    if group == 0 {
        return Err("a tensor has no groups");
    }
    let row = each.div_ceil(group).checked_mul(group).ok_or(LARGE)?;
    let total = rows.checked_mul(row).ok_or(LARGE)?;
    file.align()?;
    file.skip(match bits {
        8 => total,
        4 => total.div_ceil(2),
        _ => return Err("its weights have another width"),
    })?;
    file.align()?;
    if half == 1 {
        file.finite(total / group, is_f16_finite)?;
    } else {
        file.finite(total / group, is_f32_finite)?;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A model file of one 4-bit joiner and some layers' inputs.
    struct File {
        settings: Vec<(&'static str, i32)>,
        text: Vec<(String, String)>,
        joiner: [u32; 2],
        layer: [u32; 2],
        layers: u32,
        bias: f32,
        scale: u16,
        pieces: u32,
    }

    impl Default for File {
        fn default() -> Self {
            Self {
                settings: vec![
                    ("n_langs", 2),
                    ("shared", 32),
                    ("lang_size", 8),
                    ("left_context", 128),
                    ("chunk", 16),
                    ("num_heads.0", 4),
                    ("downsampling_factor.0", 1),
                    ("num_heads.1", 8),
                    ("downsampling_factor.1", 8),
                ],
                text: vec![("lang.0".into(), "en".into())],
                joiner: [48, 16],
                layer: [8, 16],
                layers: 1,
                bias: 1.0,
                scale: 0x3c00,
                pieces: 0,
            }
        }
    }

    impl File {
        fn with(mut self, name: &str, value: i32) -> Self {
            for (setting, to) in &mut self.settings {
                if *setting == name {
                    *to = value;
                }
            }
            self
        }

        fn check(&self) -> Result<(), Refused> {
            let mut file = b"TZF7".to_vec();
            let text = |file: &mut Vec<u8>, text: &str| {
                file.extend((text.len() as u16).to_le_bytes());
                file.extend(text.as_bytes());
            };
            file.extend((self.settings.len() as u32).to_le_bytes());
            for (name, value) in &self.settings {
                text(&mut file, name);
                file.extend(value.to_le_bytes());
            }
            file.extend((self.text.len() as u32).to_le_bytes());
            for (name, value) in &self.text {
                text(&mut file, name);
                text(&mut file, value);
            }
            file.extend((2 + self.layers).to_le_bytes());
            let layers =
                (0..self.layers).map(|at| (format!("layers.{at}.in_proj.weight"), self.layer));
            let joiner = ("joiner.output_linear.weight".to_owned(), self.joiner);
            for (name, [rows, each]) in std::iter::once(joiner).chain(layers) {
                text(&mut file, &name);
                file.extend([1, 2]);
                file.extend(rows.to_le_bytes());
                file.extend(each.to_le_bytes());
                file.push(4);
                file.extend(each.to_le_bytes());
                file.push(1);
                file.resize(file.len().next_multiple_of(4), 0);
                file.resize(file.len() + (rows * each).div_ceil(2) as usize, 0x11);
                file.resize(file.len().next_multiple_of(4), 0);
                file.extend((0..rows).flat_map(|_| self.scale.to_le_bytes()));
            }
            text(&mut file, "bias");
            file.extend([0, 1]);
            file.extend(1_u32.to_le_bytes());
            file.resize(file.len().next_multiple_of(4), 0);
            file.extend(self.bias.to_le_bytes());
            file.extend(self.pieces.to_le_bytes());
            let length = file.len() as u64;
            check(Cursor::new(file), length)
        }
    }

    #[test]
    fn a_model_within_the_limits_passes() {
        assert_eq!(File::default().check(), Ok(()));
    }

    #[test]
    fn rows_copied_for_every_language_are_limited() {
        // 2 MB in the file, 256 million weights once copied 64 times.
        let file = File {
            joiner: [1_000, 4_000],
            ..File::default()
        };
        let file = file.with("shared", 1_000).with("lang_size", 0);
        assert_eq!(file.check(), Ok(()), "for two languages");
        assert_eq!(file.with("n_langs", 64).check(), Err(LARGE));
    }

    #[test]
    fn settings_beyond_any_model_are_refused() {
        for (name, value) in [
            ("n_langs", 256),
            ("n_langs", -1),
            ("left_context", 1_024),
            ("chunk", 512),
            ("shared", i32::MAX),
        ] {
            let file = File::default().with(name, value);
            assert_eq!(file.check(), Err(SETTING), "{name} {value}");
        }
    }

    #[test]
    fn a_stream_remembers_only_so_much() {
        let file = File {
            layer: [3_000, 4],
            layers: 60,
            ..File::default()
        };
        assert_eq!(file.check(), Ok(()));
        assert_eq!(file.with("left_context", 512).check(), Err(LARGE));
    }

    #[test]
    fn the_rows_a_layer_works_on_are_limited_without_any_context() {
        let wide = |layer| {
            let file = File {
                layer,
                ..File::default()
            };
            file.with("left_context", 0).check()
        };
        assert_eq!(wide([2_048, 512]), Ok(()), "as the largest published");
        assert_eq!(wide([16_000_000, 1]), Err(LARGE), "4 GB for 64 frames");
        assert_eq!(wide([3_073, 4]), Err(LARGE));
        assert_eq!(wide([4, 12_289]), Err(LARGE));
        assert_eq!(
            wide([3_000, 12_000]),
            Err(LARGE),
            "one tensor of 36 million"
        );
    }

    #[test]
    fn attention_is_limited_by_the_rate_it_runs_at() {
        let heads = |name, count| File::default().with(name, count).check();
        assert_eq!(heads("num_heads.0", 6), Ok(()));
        assert_eq!(heads("num_heads.0", 7), Err(LARGE));
        assert_eq!(heads("num_heads.1", 64), Ok(()), "at an eighth of it");
    }

    #[test]
    fn texts_and_pieces_are_limited() {
        let long = File {
            text: (0..5)
                .map(|at| (at.to_string(), "x".repeat(60_000)))
                .collect(),
            ..File::default()
        };
        assert_eq!(long.check(), Err(LARGE));
        let pieces = File {
            pieces: u32::MAX,
            ..File::default()
        };
        assert_eq!(pieces.check(), Err(LARGE));
    }

    #[test]
    fn a_weight_that_is_no_number_is_refused() {
        for bias in [f32::NAN, f32::INFINITY] {
            let file = File {
                bias,
                ..File::default()
            };
            assert_eq!(file.check(), Err("a weight is no number"));
        }
        let file = File {
            scale: 0x7e00,
            ..File::default()
        };
        assert_eq!(file.check(), Err("a weight is no number"));
    }

    #[test]
    fn what_is_cut_short_or_something_else_is_refused() {
        assert_eq!(check(Cursor::new(b"TZF7\x01"), 5), Err(SHORT));
        assert_eq!(
            check(Cursor::new(b"GGUF1234"), 8),
            Err("it is no speech model")
        );
    }
}
