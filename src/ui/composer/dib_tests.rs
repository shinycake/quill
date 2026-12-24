//! The Windows clipboard's `CF_DIB` as a BMP file
//! (`third_party/gpui-platform-windows/src/dib.rs`, which builds anywhere).

#[allow(unreachable_pub, clippy::indexing_slicing)]
#[path = "../../../third_party/gpui-platform-windows/src/dib.rs"]
mod dib;

const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;
const RED: u32 = 0x00FF_0000;
const GREEN: u32 = 0x0000_FF00;
const BLUE: u32 = 0x0000_00FF;
const ALPHA: u32 = 0xFF00_0000;

/// The colors of a 3x2 picture, top row first, all different so that a
/// shift of even one pixel shows.
const PIXELS: [[[u8; 3]; 3]; 2] = [
    [[200, 10, 20], [30, 190, 40], [50, 60, 180]],
    [[170, 160, 10], [10, 150, 140], [130, 20, 120]],
];

/// A DIB of `PIXELS` with a header of `header` bytes (40, 108 or 124).
fn dib(header: u32, bits: u16, compression: u32, top_down: bool) -> Vec<u8> {
    let height: i32 = if top_down { -2 } else { 2 };
    let mut out = Vec::new();
    out.extend_from_slice(&header.to_le_bytes());
    out.extend_from_slice(&3_i32.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(&compression.to_le_bytes());
    out.resize(40, 0);
    if header > 40 {
        for mask in [RED, GREEN, BLUE, ALPHA] {
            out.extend_from_slice(&mask.to_le_bytes());
        }
        out.resize(header as usize, 0);
    } else if compression == BI_BITFIELDS {
        for mask in [RED, GREEN, BLUE] {
            out.extend_from_slice(&mask.to_le_bytes());
        }
    }
    let mut rows: Vec<_> = PIXELS.iter().collect();
    if !top_down {
        rows.reverse();
    }
    for row in rows {
        let start = out.len();
        for [r, g, b] in row {
            out.extend_from_slice(&[*b, *g, *r]);
            if bits == 32 {
                out.push(255);
            }
        }
        while (out.len() - start) % 4 != 0 {
            out.push(0);
        }
    }
    out
}

fn decoded(dib: &[u8]) -> Vec<[u8; 3]> {
    let bmp = dib::convert_dib_to_bmp(dib).expect("a BMP");
    let picture = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp)
        .expect("decodes")
        .to_rgb8();
    assert_eq!(picture.dimensions(), (3, 2));
    picture.pixels().map(|pixel| pixel.0).collect()
}

#[test]
fn every_usual_dib_becomes_the_same_picture() {
    let wanted: Vec<[u8; 3]> = PIXELS.concat();
    let mut wrong = Vec::new();
    for (header, bits, compression) in [
        (40, 24, BI_RGB),
        (40, 32, BI_RGB),
        (40, 32, BI_BITFIELDS),
        (108, 24, BI_RGB),
        (108, 32, BI_BITFIELDS),
        (124, 32, BI_RGB),
        (124, 32, BI_BITFIELDS),
    ] {
        for top_down in [false, true] {
            if decoded(&dib(header, bits, compression, top_down)) != wanted {
                wrong.push((header, bits, compression, top_down));
            }
        }
    }
    assert_eq!(wrong, [], "(header, bits, compression, top down)");
}

#[test]
fn a_header_cut_short_is_refused() {
    assert_eq!(dib::convert_dib_to_bmp(&[0; 39]), None);
}
