//! Text decoding shared by the previews that show a file's text.

/// `bytes` as text, or `None` when they are not text in an encoding that can be
/// recognised: UTF-8, UTF-16 with a byte order mark, or the system's ANSI code
/// page on Windows.
pub(crate) fn decode_text(bytes: Vec<u8>) -> Option<String> {
    let unit: fn([u8; 2]) -> u16 = match bytes.get(..2) {
        Some([0xff, 0xfe]) => u16::from_le_bytes,
        Some([0xfe, 0xff]) => u16::from_be_bytes,
        _ => {
            return match String::from_utf8(bytes) {
                Ok(text) => Some(match text.strip_prefix('\u{feff}') {
                    Some(rest) => rest.to_owned(),
                    None => text,
                }),
                Err(error) => decode_ansi(error.as_bytes()),
            }
        }
    };
    if bytes.len() % 2 != 0 {
        return None;
    }
    let units: Vec<u16> = bytes[2..]
        .chunks_exact(2)
        .map(|pair| unit([pair[0], pair[1]]))
        .collect();
    String::from_utf16(&units).ok()
}

/// `bytes` read with the system's ANSI code page, which is what older Windows
/// programs write. `None` when they are not valid text in it, and always on
/// systems that have no such code page.
pub(crate) fn decode_ansi(bytes: &[u8]) -> Option<String> {
    #[cfg(windows)]
    {
        decode_code_page(bytes, windows::Win32::Globalization::CP_ACP)
    }
    #[cfg(not(windows))]
    {
        let _ = bytes;
        None
    }
}

/// `bytes` read with a Windows code page. Most byte sequences are valid in a
/// single-byte code page, so control characters that text files do not contain
/// mark the data as binary.
#[cfg(windows)]
#[allow(unsafe_code)]
fn decode_code_page(bytes: &[u8], code_page: u32) -> Option<String> {
    use windows::Win32::Globalization::{MultiByteToWideChar, MB_ERR_INVALID_CHARS};
    // UTF-16 never needs more units than the encoded text has bytes.
    let mut wide = vec![0u16; bytes.len()];
    // SAFETY: both buffers are valid slices for the duration of the call.
    let len =
        unsafe { MultiByteToWideChar(code_page, MB_ERR_INVALID_CHARS, bytes, Some(&mut wide)) };
    let len = usize::try_from(len).ok().filter(|&len| len > 0)?;
    let text = String::from_utf16(&wide[..len]).ok()?;
    let is_text = !text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{c}' | '\u{1b}'));
    is_text.then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str, unit: fn(u16) -> [u8; 2]) -> Vec<u8> {
        "\u{feff}"
            .encode_utf16()
            .chain(text.encode_utf16())
            .flat_map(unit)
            .collect()
    }

    #[test]
    fn utf16_with_a_byte_order_mark_is_text() {
        for unit in [u16::to_le_bytes, u16::to_be_bytes] {
            let decoded = decode_text(utf16("메모 📁\r\nnotes", unit));
            assert_eq!(decoded.as_deref(), Some("메모 📁\r\nnotes"));
        }
    }

    #[test]
    fn broken_utf16_is_not_text() {
        assert_eq!(decode_text(vec![0xff, 0xfe, b'a']), None);
        // High surrogate without its pair.
        assert_eq!(decode_text(vec![0xff, 0xfe, 0x00, 0xd8, b'a', 0]), None);
    }

    #[test]
    fn utf8_byte_order_mark_is_not_part_of_the_text() {
        let decoded = decode_text(b"\xef\xbb\xbf# Title".to_vec());
        assert_eq!(decoded.as_deref(), Some("# Title"));
    }

    #[test]
    fn plain_utf8_is_unchanged_and_binary_is_not_text() {
        assert_eq!(decode_text("한글".into()).as_deref(), Some("한글"));
        assert_eq!(decode_text(vec![0x89, b'P', 0, 0xff, 0xfe, 1]), None);
    }

    #[cfg(windows)]
    #[test]
    fn code_page_text_decodes_but_binary_with_that_code_page_does_not() {
        // "메모" in code page 949.
        let raw = [0xb8, 0xde, 0xb8, 0xf0];
        assert_eq!(decode_code_page(&raw, 949).as_deref(), Some("메모"));
        assert_eq!(decode_code_page(&[0xb8], 949), None);
        assert_eq!(decode_code_page(b"\xb8\xde\x00\x01", 949), None);
    }
}
