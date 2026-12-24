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
    if header_size < BITMAPINFOHEADER {
        return None;
    }
    // A palette picture without a count has one for every value.
    let colors = if colors_used == 0 && bit_count <= 8 {
        1u32 << bit_count
    } else {
        colors_used
    };

    // The color masks follow a 40-byte header. The V4 and V5 headers hold
    // them inside, and a program may write them after the header as well.
    let masks = match compression {
        BI_BITFIELDS if header_size == BITMAPINFOHEADER => 12,
        BI_ALPHABITFIELDS if header_size == BITMAPINFOHEADER => 16,
        BI_BITFIELDS if masks_repeated(dib, header_size, colors) => 12,
        _ => 0,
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

/// Whether the red, green and blue masks of a V4 or V5 header are written
/// again after it: the 12 bytes there equal them, and the data is long enough
/// for them, the palette and the pixels.
fn masks_repeated(dib: &[u8], header_size: u32, colors: u32) -> bool {
    let read = |at: usize| -> Option<i32> {
        Some(i32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?))
    };
    let repeated = || -> Option<bool> {
        let header = usize::try_from(header_size).ok()?;
        let inside = dib.get(40..52)?;
        let after = dib.get(header..header.checked_add(12)?)?;
        let width = u64::from(read(4)?.unsigned_abs());
        let height = u64::from(read(8)?.unsigned_abs());
        let bits = u64::from(u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?));
        let stride = width.checked_mul(bits)?.checked_add(31)? / 32 * 4;
        let needed = stride
            .checked_mul(height)?
            .checked_add(u64::from(header_size) + 12 + u64::from(colors) * 4)?;
        Some(inside == after && u64::try_from(dib.len()).ok()? >= needed)
    };
    repeated().unwrap_or(false)
}
