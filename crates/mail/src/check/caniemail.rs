//! The embedded caniemail table, `data/caniemail.tsv`, which the `compact-caniemail` bin
//! writes from the pinned checkout. Read once, on the first HTML check.

use std::collections::HashMap;
use std::sync::LazyLock;

const TABLE: &str = include_str!("../../data/caniemail.tsv");

/// How a client supports a feature, from its latest caniemail test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Support {
    Yes,
    Partial,
    No,
    /// Unknown, or not tested.
    Unknown,
}

pub(crate) struct Feature {
    pub title: &'static str,
    /// One entry per client, in the order of [`Dataset::clients`].
    pub support: Vec<Support>,
}

pub(crate) struct Dataset {
    pub revision: &'static str,
    /// Labels such as `Outlook Windows`, in caniemail's order.
    pub clients: Vec<String>,
    pub features: HashMap<&'static str, Feature>,
}

pub(crate) static DATASET: LazyLock<Dataset> = LazyLock::new(|| parse(TABLE));

fn parse(table: &'static str) -> Dataset {
    let mut families = HashMap::new();
    let mut platforms = HashMap::new();
    let mut dataset = Dataset {
        revision: "",
        clients: Vec::new(),
        features: HashMap::new(),
    };
    for line in table.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.split('\t');
        let (Some(first), Some(second)) = (fields.next(), fields.next()) else {
            continue;
        };
        match first {
            "family" => {
                families.insert(second, fields.next().unwrap_or(second));
            }
            "platform" => {
                platforms.insert(second, fields.next().unwrap_or(second));
            }
            "revision" => dataset.revision = second,
            "clients" => {
                dataset.clients = std::iter::once(second)
                    .chain(fields)
                    .map(|column| {
                        let (family, platform) = column.split_once('/').unwrap_or((column, ""));
                        label(
                            families.get(family).copied().unwrap_or(family),
                            platforms.get(platform).copied().unwrap_or(platform),
                        )
                    })
                    .collect();
            }
            slug => {
                let codes = fields.next().unwrap_or_default();
                let support = codes
                    .chars()
                    .map(|code| match code {
                        'y' => Support::Yes,
                        'a' => Support::Partial,
                        'n' => Support::No,
                        _ => Support::Unknown,
                    })
                    .collect();
                dataset.features.insert(
                    slug,
                    Feature {
                        title: second,
                        support,
                    },
                );
            }
        }
    }
    dataset
}

/// `Gmail Android`, or the platform alone when it names the family, as `Outlook.com` does.
fn label(family: &str, platform: &str) -> String {
    if platform.starts_with(family) {
        platform.to_owned()
    } else {
        format!("{family} {platform}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_holds_every_pinned_feature_and_client() {
        let dataset = &*DATASET;
        assert_eq!(dataset.revision, "cb8109c3f8658e003aa064b47a71b232ddc28d39");
        assert_eq!(dataset.features.len(), 308);
        assert_eq!(dataset.clients.len(), 48);
        assert!(dataset.clients.iter().any(|client| client == "Outlook.com"));
        assert!(
            dataset
                .clients
                .iter()
                .any(|client| client == "Outlook Windows")
        );
        let flex = &dataset.features["css-display-flex"];
        assert_eq!(flex.title, "display:flex");
        let windows = dataset.clients.iter().position(|c| c == "Outlook Windows");
        assert_eq!(flex.support[windows.unwrap()], Support::No);
    }
}
