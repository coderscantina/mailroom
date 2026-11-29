//! Transfer and charset decoding as the mail model defines them, where the rules are stricter
//! than what `mail-parser` does by default.

use std::borrow::Cow;

use encoding_rs::Encoding;

const INVALID: u8 = 0xff;

/// Maps a byte to its base64 value, or [`INVALID`].
const BASE64: [u8; 256] = {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut table = [INVALID; 256];
    let mut i = 0;
    while i < alphabet.len() {
        table[alphabet[i] as usize] = i as u8;
        i += 1;
    }
    table
};

/// A base64 body, read leniently: whitespace is ignored, every complete group of four
/// decodes, a trailing group of two or three characters gives one or two bytes and a trailing
/// single character is dropped. Padding ends a group.
pub(crate) struct Base64 {
    /// False when the body has characters outside the alphabet, or its length without
    /// whitespace is not a multiple of four.
    pub valid: bool,
}

impl Base64 {
    /// Checks a body without decoding it.
    pub fn scan(body: &[u8]) -> Self {
        walk(body, |_| {})
    }

    /// Decodes a body. The result is the same for a valid and an invalid one.
    pub fn decode(body: &[u8]) -> (Vec<u8>, Self) {
        let mut out = Vec::with_capacity(body.len() / 4 * 3 + 2);
        let scan = walk(body, |bytes| out.extend_from_slice(bytes));
        (out, scan)
    }
}

fn walk(body: &[u8], mut emit: impl FnMut(&[u8])) -> Base64 {
    let mut valid = true;
    let mut symbols = 0usize;
    let mut group = [0u8; 4];
    let mut filled = 0;
    let mut flush = |group: &[u8; 4], filled: usize| {
        let bytes = [
            group[0] << 2 | group[1] >> 4,
            group[1] << 4 | group[2] >> 2,
            group[2] << 6 | group[3],
        ];
        // Two characters carry one byte, three carry two, four carry three.
        emit(&bytes[..filled.saturating_sub(1)]);
    };
    for &byte in body {
        let value = BASE64[byte as usize];
        if value != INVALID {
            symbols += 1;
            group[filled] = value;
            filled += 1;
            if filled == 4 {
                flush(&group, 4);
                group = [0; 4];
                filled = 0;
            }
        } else if byte == b'=' {
            symbols += 1;
            flush(&group, filled);
            group = [0; 4];
            filled = 0;
        } else if !byte.is_ascii_whitespace() {
            valid = false;
        }
    }
    flush(&group, filled);
    Base64 {
        valid: valid && symbols.is_multiple_of(4),
    }
}

/// The encoding a charset label names, by the WHATWG Encoding Standard. `None` for an
/// unknown label.
pub(crate) fn charset(label: &str) -> Option<&'static Encoding> {
    Encoding::for_label(label.as_bytes())
}

/// Decodes body bytes with `label`. No label and an unknown label decode as UTF-8, invalid
/// sequences become U+FFFD, and a byte order mark does not switch the encoding.
pub(crate) fn text<'a>(bytes: Cow<'a, [u8]>, label: Option<&str>) -> Cow<'a, str> {
    let encoding = label.and_then(charset).unwrap_or(encoding_rs::UTF_8);
    match bytes {
        Cow::Borrowed(bytes) => encoding.decode_without_bom_handling(bytes).0,
        Cow::Owned(bytes) => {
            if encoding == encoding_rs::UTF_8 {
                // Keeps the buffer when it already is valid UTF-8, the common case.
                return Cow::Owned(match String::from_utf8(bytes) {
                    Ok(text) => text,
                    Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
                });
            }
            Cow::Owned(encoding.decode_without_bom_handling(&bytes).0.into_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(body: &str) -> (Vec<u8>, bool) {
        let (bytes, scan) = Base64::decode(body.as_bytes());
        assert_eq!(Base64::scan(body.as_bytes()).valid, scan.valid);
        (bytes, scan.valid)
    }

    #[test]
    fn base64_decodes_leniently() {
        assert_eq!(decode("aGVsbG8="), (b"hello".to_vec(), true));
        assert_eq!(decode("aGVs\r\nbG8=\r\n"), (b"hello".to_vec(), true));
        // A trailing group of three, two and one characters.
        assert_eq!(decode("aGVsbG8"), (b"hello".to_vec(), false));
        assert_eq!(decode("aGVsbA"), (b"hell".to_vec(), false));
        assert_eq!(decode("aGVsb"), (b"hel".to_vec(), false));
        // A character outside the alphabet is skipped and reported.
        assert_eq!(decode("aGVs*bG8="), (b"hello".to_vec(), false));
        // Padding ends a group, so joined bodies decode.
        assert_eq!(decode("aA==aQ=="), (b"hi".to_vec(), true));
        assert_eq!(decode(""), (Vec::new(), true));
    }

    #[test]
    fn text_follows_the_encoding_standard() {
        let latin = Cow::Borrowed(&b"caf\xe9 \x80"[..]);
        assert_eq!(text(latin.clone(), Some("iso-8859-1")), "café €");
        assert_eq!(text(latin.clone(), Some("US-ASCII")), "café €");
        assert_eq!(text(latin, Some("x-nope")), "caf\u{fffd} \u{fffd}");
        assert_eq!(text(Cow::Owned(b"ok \xff".to_vec()), None), "ok \u{fffd}");
        assert!(charset("x-nope").is_none());
    }
}
