use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8};

/// Decodes text of unknown encoding: BOM first, then strict UTF-8, then a
/// guess. Never fails; undecodable bytes become U+FFFD.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some((enc, bom_len)) = Encoding::for_bom(bytes) {
        let body = bytes.get(bom_len..).unwrap_or_default();
        return enc.decode_without_bom_handling(body).0.into_owned();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_owned();
    }
    if let Some(enc) = bomless_utf16(bytes) {
        return enc.decode_without_bom_handling(bytes).0.into_owned();
    }
    let mut detector = chardetng::EncodingDetector::new();
    detector.feed(bytes, true);
    let enc = detector.guess(None, true);
    if enc == UTF_8 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    enc.decode_without_bom_handling(bytes).0.into_owned()
}

/// UTF-16 without a BOM shows up as Latin text with every other byte zero.
fn bomless_utf16(bytes: &[u8]) -> Option<&'static Encoding> {
    let sample = bytes.get(..bytes.len().min(4096)).unwrap_or(bytes);
    if sample.len() < 8 {
        return None;
    }
    let (mut even_zero, mut odd_zero) = (0usize, 0usize);
    for (i, &b) in sample.iter().enumerate() {
        if b == 0 {
            if i % 2 == 0 {
                even_zero += 1;
            } else {
                odd_zero += 1;
            }
        }
    }
    let half = sample.len() / 2;
    if odd_zero * 10 > half * 7 && even_zero * 10 < half {
        Some(UTF_16LE)
    } else if even_zero * 10 > half * 7 && odd_zero * 10 < half {
        Some(UTF_16BE)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_and_bom() {
        assert_eq!(decode_text("héllo".as_bytes()), "héllo");
        assert_eq!(decode_text(b"\xEF\xBB\xBFabc"), "abc");
        assert_eq!(decode_text(b"\xFF\xFEa\x00b\x00"), "ab");
    }

    #[test]
    fn utf16_without_bom() {
        let bytes: Vec<u8> = "plain text here"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode_text(&bytes), "plain text here");
    }

    #[test]
    fn windows_1252_fallback() {
        // "café" in windows-1252
        let s = decode_text(b"caf\xE9 au lait, cr\xE8me br\xFBl\xE9e et caf\xE9");
        assert!(s.starts_with("caf") && !s.contains('\u{FFFD}'), "{s}");
    }
}
