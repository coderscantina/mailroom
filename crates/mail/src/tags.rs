//! Tag names and the tags a message brings along (mail model, "Tags").

/// The most tags a message can have.
pub const MAX_TAGS: usize = 32;

const MAX_TAG_LEN: usize = 64;

/// A tag name in its stored form: trimmed and lowercased, every character outside
/// `[a-z0-9._-]` replaced by `-`, leading `-`, `.` and `_` removed, cut at 64 characters.
/// `None` when nothing is left.
pub fn normalize_tag(raw: &str) -> Option<String> {
    let mapped: String = raw
        .trim()
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'a'..='z' | '0'..='9' | '-' | '_' | '.' => c,
            _ => '-',
        })
        .collect();
    let name: String = mapped
        .trim_start_matches(['-', '.', '_'])
        .chars()
        .take(MAX_TAG_LEN)
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Tag names as a user or a rule gives them, normalized, without empty names and duplicates,
/// in their first order.
pub fn normalize_tags<S: AsRef<str>>(raw: &[S]) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in raw.iter().filter_map(|tag| normalize_tag(tag.as_ref())) {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    tags
}

/// The tags in a recipient's plus-address: each `+` segment of the local part after the first
/// `+`, so `qa+smoke+eu@x` gives `smoke` and `eu`.
pub(crate) fn plus_tags(address: &str) -> impl Iterator<Item = String> {
    let local = address.rsplit_once('@').map_or(address, |(local, _)| local);
    local.split('+').skip(1).filter_map(normalize_tag)
}

/// Joins tag sources in order into the stored list: duplicates dropped keeping the first, at
/// most [`MAX_TAGS`].
pub fn merge_tags<'a>(sources: impl IntoIterator<Item = &'a [String]>) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in sources.into_iter().flatten() {
        if tags.len() == MAX_TAGS {
            break;
        }
        if !tags.contains(tag) {
            tags.push(tag.clone());
        }
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_names_normalize() {
        assert_eq!(
            normalize_tag(" Nightly Build ").as_deref(),
            Some("nightly-build")
        );
        assert_eq!(normalize_tag("._-v1.2_rc").as_deref(), Some("v1.2_rc"));
        assert_eq!(normalize_tag(&"x".repeat(70)).map(|t| t.len()), Some(64));
        assert_eq!(normalize_tag(" - "), None);
        assert_eq!(normalize_tags(&["A b", "a-b", "", "c"]), ["a-b", "c"]);
    }

    #[test]
    fn plus_addresses_give_tags() {
        let tags = |address| plus_tags(address).collect::<Vec<_>>();
        assert_eq!(tags("qa+smoke+eu@example.test"), ["smoke", "eu"]);
        assert_eq!(tags("qa@example.test"), [""; 0]);
        assert_eq!(tags("qa+@example.test"), [""; 0]);
        assert_eq!(tags("qa+Tag One@example.test"), ["tag-one"]);
    }

    #[test]
    fn merging_drops_duplicates_and_caps() {
        let plus = ["a".to_owned(), "b".to_owned()];
        let many: Vec<String> = (0..40).map(|i| format!("t{i}")).collect();
        let merged = merge_tags([&plus[..], &["b".to_owned(), "c".to_owned()], &many]);
        assert_eq!(merged.len(), MAX_TAGS);
        assert_eq!(&merged[..4], ["a", "b", "c", "t0"]);
    }
}
