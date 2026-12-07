//! The BIF file Emby keeps seek-bar thumbnails in: a header, an index of (time, offset) and the JPEGs.

const MAGIC: [u8; 8] = [0x89, b'B', b'I', b'F', 0x0d, 0x0a, 0x1a, 0x0a];
const INDEX_AT: usize = 64;

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The JPEG for `secs`; None when this isn't a BIF or it holds nothing.
pub fn picture(data: &[u8], secs: f64) -> Option<&[u8]> {
    if data.get(..8)? != MAGIC {
        return None;
    }
    let count = u32_at(data, 12)? as usize;
    // Milliseconds per step of the index's time column.
    let unit = match u32_at(data, 16)? {
        0 => 1000,
        n => n,
    };
    let wanted = (secs.max(0.0) * 1000.0 / f64::from(unit)) as u32;
    let entry = |i: usize| Some((u32_at(data, INDEX_AT + i * 8)?, u32_at(data, INDEX_AT + i * 8 + 4)? as usize));
    let mut found = None;
    for i in 0..count {
        if entry(i)?.0 > wanted && found.is_some() {
            break;
        }
        found = Some(i);
    }
    let i = found?;
    // The entry after the last picture marks where it ends.
    data.get(entry(i)?.1..entry(i + 1)?.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_picture_at_or_before_the_time() {
        let mut data = MAGIC.to_vec();
        for v in [0u32, 2, 10_000] {
            data.extend(v.to_le_bytes());
        }
        data.resize(INDEX_AT, 0);
        for (time, offset) in [(0u32, 88u32), (1, 91), (u32::MAX, 94)] {
            data.extend(time.to_le_bytes());
            data.extend(offset.to_le_bytes());
        }
        data.extend(b"onetwo");
        assert_eq!(picture(&data, 0.0), Some(&b"one"[..]));
        assert_eq!(picture(&data, 9.9), Some(&b"one"[..]));
        assert_eq!(picture(&data, 10.0), Some(&b"two"[..]));
        assert_eq!(picture(&data, 999.0), Some(&b"two"[..]));
        assert_eq!(picture(b"not a bif", 0.0), None);
        assert_eq!(picture(&data[..40], 0.0), None);
    }
}
