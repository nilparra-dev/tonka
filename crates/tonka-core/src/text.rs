//! Reading the text of a file that `git diff` calls binary.
//!
//! Git treats a file with NUL bytes as binary and reports no hunks for it. A
//! UTF-16 file with a BOM is full of NULs, so it lands there, while the
//! scanner reads it anyway because it sniffs the BOM. This module gives the
//! diff code the same view of those files, without pulling in an encoding
//! crate: only the BOMs Tonka can round-trip are recognised.

/// The text of a file, or `None` when it is not text Tonka can read.
///
/// UTF-8, UTF-8 with a BOM, and UTF-16 LE/BE with a BOM are decoded. Anything
/// else, a NUL in a UTF-8 file or an unpaired UTF-16 surrogate, is binary.
pub fn decode(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return utf8(rest);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        return utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        return utf16(rest, u16::from_be_bytes);
    }
    utf8(bytes)
}

fn utf8(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    // The same rule the scanner uses: a NUL means binary data.
    (!text.contains('\0')).then(|| text.to_owned())
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| unit(*pair))
        .collect();
    let text = String::from_utf16(&units).ok()?;
    (!text.contains('\0')).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLES: [&str; 4] = [
        "// TODO: a todo 😀\r\nsecond line\r\n",
        "",
        "no newline at the end",
        "línea con acentos\r\n",
    ];

    fn utf16le(text: &str) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xfe];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    fn utf16be(text: &str) -> Vec<u8> {
        let mut bytes = vec![0xfe, 0xff];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_be_bytes());
        }
        bytes
    }

    #[test]
    fn reads_utf8_with_and_without_a_bom() {
        for sample in SAMPLES {
            assert_eq!(decode(sample.as_bytes()).as_deref(), Some(sample));
            let mut with_bom = vec![0xef, 0xbb, 0xbf];
            with_bom.extend_from_slice(sample.as_bytes());
            assert_eq!(decode(&with_bom).as_deref(), Some(sample));
        }
    }

    #[test]
    fn reads_utf16_in_both_byte_orders() {
        for sample in SAMPLES {
            assert_eq!(decode(&utf16le(sample)).as_deref(), Some(sample));
            assert_eq!(decode(&utf16be(sample)).as_deref(), Some(sample));
        }
    }

    #[test]
    fn rejects_binary_and_broken_text() {
        assert_eq!(decode(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(decode(b"text\0with a nul"), None);
        assert_eq!(decode(&[0xff, 0xfe, 0x00]), None, "odd length");
        // An unpaired high surrogate is not valid UTF-16.
        assert_eq!(decode(&[0xff, 0xfe, 0x00, 0xd8]), None);
        assert_eq!(decode(&[0x80, 0x81]), None);
    }
}
