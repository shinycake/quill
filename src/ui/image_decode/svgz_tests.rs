//! Compressed SVG (`.svgz` bytes, which also open under an `.svg` name):
//! what they unpack to is bounded, in the file and in pictures inside it.

use super::{DecodeError, DecodeSize, READ_BYTES_LIMIT, decode_image};
use base64::Engine as _;
use std::io::Write;
use std::path::Path;

const RED: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#f00"/></svg>"##;

/// `svg` with `padding` spaces behind it, gzipped.
fn svgz(svg: &str, padding: usize) -> Vec<u8> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(svg.as_bytes()).unwrap();
    gz.write_all(&vec![b' '; padding]).unwrap();
    gz.finish().unwrap()
}

/// An SVG showing each of `pictures` in the same place.
fn holding(pictures: &[&[u8]]) -> String {
    let images: String = pictures
        .iter()
        .map(|picture| {
            let data = base64::engine::general_purpose::STANDARD.encode(picture);
            format!(r#"<image width="10" height="10" href="data:image/svg+xml;base64,{data}"/>"#)
        })
        .collect();
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{images}</svg>"#)
}

fn decode(bytes: &[u8]) -> Result<[u8; 4], DecodeError> {
    decode_image(bytes, Some(Path::new("a.svg")), DecodeSize::FULL)
        .map(|image| image.get_pixel(5, 5).0)
}

const IS_RED: Result<[u8; 4], DecodeError> = Ok([255, 0, 0, 255]);
const IS_EMPTY: Result<[u8; 4], DecodeError> = Ok([0, 0, 0, 0]);

#[test]
fn a_compressed_svg_still_opens_alone_and_inside_another() {
    let small = svgz(RED, 0);
    assert_eq!(decode(&small), IS_RED);
    assert_eq!(decode(holding(&[&small]).as_bytes()), IS_RED);
    assert_eq!(decode(holding(&[RED.as_bytes()]).as_bytes()), IS_RED);
}

#[test]
fn a_compressed_svg_that_unpacks_past_the_file_limit_is_refused() {
    let bomb = svgz(RED, READ_BYTES_LIMIT as usize);
    assert!(bomb.len() < 1024 * 1024, "{} bytes", bomb.len());
    assert_eq!(decode(&bomb), Err(DecodeError::TooLarge));
    // Inside another SVG, only the picture is left out.
    assert_eq!(decode(holding(&[&bomb]).as_bytes()), IS_EMPTY);
}

#[test]
fn pictures_inside_an_svg_share_one_limit() {
    let half = svgz(RED, READ_BYTES_LIMIT as usize / 2);
    let blue = svgz(&RED.replace("#f00", "#00f"), READ_BYTES_LIMIT as usize / 2);
    assert_eq!(decode(holding(&[&half]).as_bytes()), IS_RED);
    assert_eq!(decode(holding(&[&half, &blue]).as_bytes()), IS_RED);
}

#[test]
fn a_damaged_or_twice_compressed_svg_is_refused() {
    let small = svgz(RED, 0);
    let cut = &small[..small.len() / 2];
    assert!(matches!(decode(cut), Err(DecodeError::Failed(_))));
    let mut twice = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    twice.write_all(&small).unwrap();
    let twice = twice.finish().unwrap();
    assert!(matches!(decode(&twice), Err(DecodeError::Failed(_))));
}

/// gzip checks its trailer after it handed everything over, so a damaged
/// picture costs the memory of a sound one and must count like one.
#[test]
fn damaged_pictures_inside_an_svg_count_against_the_limit() {
    let half = svgz(RED, READ_BYTES_LIMIT as usize / 2);
    let cut = &half[..half.len() - 8];
    let mut bad_crc = half.clone();
    bad_crc[half.len() - 8] ^= 0xFF;
    let red = svgz(RED, 0);
    for damaged in [cut, &bad_crc[..]] {
        // One leaves room for the next picture, two leave none.
        assert_eq!(decode(holding(&[damaged, &red]).as_bytes()), IS_RED);
        assert_eq!(
            decode(holding(&[damaged, damaged, &red]).as_bytes()),
            IS_EMPTY
        );
    }
}
