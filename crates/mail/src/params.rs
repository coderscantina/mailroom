//! RFC 2231 parameter values. `mail-parser` reads them, but when a header gives both a plain
//! `filename` and an extended one it joins the two, and the mail model wants the extended
//! form to win.

use crate::decode;

/// The `filename` of a `Content-Disposition` value given in extended form: `filename*`, or
/// the continuations `filename*0`, `filename*1*` and so on. `None` when there is none.
pub(crate) fn extended_filename(header: &[u8]) -> Option<String> {
    let mut whole = None;
    let mut segments: Vec<(u32, bool, Vec<u8>)> = Vec::new();
    for (name, value) in params(header) {
        let Some(suffix) = strip_prefix_ignore_case(name, b"filename*") else {
            continue;
        };
        if suffix.is_empty() {
            whole.get_or_insert(value);
            continue;
        }
        let (index, encoded) = match suffix.strip_suffix(b"*") {
            Some(index) => (index, true),
            None => (suffix, false),
        };
        if let Some(index) = std::str::from_utf8(index).ok().and_then(|i| i.parse().ok()) {
            segments.push((index, encoded, value));
        }
    }
    if let Some(value) = whole {
        let (charset, data) = split_charset(&value);
        return Some(decode::text(percent_decode(data).into(), charset).into_owned());
    }
    segments.sort_by_key(|(index, ..)| *index);
    let (_, first_encoded, first) = segments.first()?;
    // Only the first segment names the charset, and only when it is an encoded one.
    let (charset, first_data) = if *first_encoded {
        split_charset(first)
    } else {
        (None, &first[..])
    };
    let mut bytes = Vec::new();
    for (position, (_, encoded, value)) in segments.iter().enumerate() {
        let data = if position == 0 { first_data } else { value };
        if *encoded {
            bytes.extend(percent_decode(data));
        } else {
            bytes.extend_from_slice(data);
        }
    }
    Some(decode::text(bytes.into(), charset).into_owned())
}

/// The `name=value` parameters after the first `;`, quoted values unquoted.
fn params(header: &[u8]) -> impl Iterator<Item = (&[u8], Vec<u8>)> {
    let mut rest = header;
    std::iter::from_fn(move || {
        loop {
            let start = rest.iter().position(|&b| b == b';')? + 1;
            rest = &rest[start..];
            let end = rest
                .iter()
                .position(|&b| b == b'=' || b == b';')
                .unwrap_or(rest.len());
            if rest.get(end) != Some(&b'=') {
                continue;
            }
            let name = rest[..end].trim_ascii();
            let (value, after) = read_value(&rest[end + 1..]);
            rest = after;
            return Some((name, value));
        }
    })
}

/// Reads a quoted string or a token, and returns it with the input that follows.
fn read_value(input: &[u8]) -> (Vec<u8>, &[u8]) {
    let input = input.trim_ascii_start();
    let Some(quoted) = input.strip_prefix(b"\"") else {
        let end = input.iter().position(|&b| b == b';').unwrap_or(input.len());
        return (input[..end].trim_ascii_end().to_vec(), &input[end..]);
    };
    let mut value = Vec::new();
    let mut bytes = quoted.iter().enumerate();
    while let Some((at, &byte)) = bytes.next() {
        match byte {
            b'"' => return (value, &quoted[at + 1..]),
            b'\\' => value.extend(bytes.next().map(|(_, &escaped)| escaped)),
            _ => value.push(byte),
        }
    }
    (value, &[])
}

/// Splits `charset'language'data` into the charset and the data.
fn split_charset(value: &[u8]) -> (Option<&str>, &[u8]) {
    let mut fields = value.splitn(3, |&b| b == b'\'');
    match (fields.next(), fields.next(), fields.next()) {
        (Some(charset), Some(_language), Some(data)) => {
            let charset = std::str::from_utf8(charset).ok().filter(|c| !c.is_empty());
            (charset, data)
        }
        _ => (None, value),
    }
}

fn percent_decode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut rest = data;
    while let Some((&byte, tail)) = rest.split_first() {
        let hex = (byte == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match hex {
            Some(decoded) => {
                out.push(decoded);
                rest = &tail[2..];
            }
            None => {
                out.push(byte);
                rest = tail;
            }
        }
    }
    out
}

fn strip_prefix_ignore_case<'a>(value: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    let (head, tail) = value.split_at_checked(prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then_some(tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(header: &str) -> Option<String> {
        extended_filename(header.as_bytes())
    }

    #[test]
    fn extended_file_names_decode() {
        assert_eq!(
            name(" attachment; filename*=UTF-8''%C3%9Cbersicht%20Q4.png").as_deref(),
            Some("Übersicht Q4.png")
        );
        assert_eq!(
            name(" attachment; filename=\"fallback.pdf\"; filename*0*=iso-8859-1''Cl%E9; filename*1*=a%2Epdf")
                .as_deref(),
            Some("Cléa.pdf")
        );
        assert_eq!(
            name(" attachment;\r\n filename*1=\"two.txt\";\r\n filename*0=\"one \"").as_deref(),
            Some("one two.txt")
        );
        assert_eq!(name(" attachment; filename=\"plain; name.txt\""), None);
        assert_eq!(name(" inline"), None);
    }
}
