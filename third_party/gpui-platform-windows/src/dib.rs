//! Clipboard bitmaps. No Windows imports, so Quill's tests run it anywhere.

const BI_BITFIELDS: u32 = 3;
const BI_ALPHABITFIELDS: u32 = 6;
const BITMAPINFOHEADER: u32 = 40;

/// DIB is BMP without the 14-byte BITMAPFILEHEADER. Prepend one.
pub(crate) fn convert_dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }

    let header_size = u32::from_le_bytes(dib.get(0..4)?.try_into().ok()?);
    let bit_count = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let compression = u32::from_le_bytes(dib.get(16..20)?.try_into().ok()?);
    let colors_used = u32::from_le_bytes(dib.get(32..36)?.try_into().ok()?);

    // The color masks follow a 40-byte header; the V4 and V5 headers hold
    // them inside.
    let masks = match compression {
        BI_BITFIELDS if header_size == BITMAPINFOHEADER => 12,
        BI_ALPHABITFIELDS if header_size == BITMAPINFOHEADER => 16,
        _ => 0,
    };
    // A palette picture without a count has one for every value.
    let colors = if colors_used == 0 && bit_count <= 8 {
        1u32 << bit_count
    } else {
        colors_used
    };

    let pixel_offset = colors
        .checked_mul(4)?
        .checked_add(14 + masks)?
        .checked_add(header_size)?;
    let file_size = u32::try_from(dib.len()).ok()?.checked_add(14)?;

    let mut bmp = Vec::with_capacity(file_size as usize);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&file_size.to_le_bytes());
    bmp.extend_from_slice(&[0u8; 4]); // reserved
    bmp.extend_from_slice(&pixel_offset.to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(bmp)
}
