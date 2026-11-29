//! Compacts the pinned caniemail checkout into `crates/mail/data/caniemail.tsv`, the table
//! the HTML check embeds: `cargo run -p mailroom-mail --bin compact-caniemail -- <checkout>`.
//!
//! The checkout is the commit `sources/manifest.json` pins, cloned into the ignored
//! `.sources/caniemail`. Each feature keeps its slug, title and, per client and platform, the
//! support code of its latest test: `y`, `a` (partial), `n`, `u` (unknown) or `-` (not
//! tested). Notes and test links stay upstream. The license notice heads the file, so it
//! ships inside the binary with the data.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// A flow-map value from a feature's front matter.
#[derive(Debug)]
enum Value {
    Text(String),
    Map(Vec<(String, Value)>),
}

fn main() -> ExitCode {
    let Some(checkout) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: compact-caniemail <caniemail checkout>");
        return ExitCode::FAILURE;
    };
    match compact(&checkout) {
        Ok(table) => {
            let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/caniemail.tsv");
            if let Err(error) = std::fs::write(&out, table) {
                eprintln!("{}: {error}", out.display());
                return ExitCode::FAILURE;
            }
            println!("wrote {}", out.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn compact(checkout: &Path) -> Result<String, String> {
    let read =
        |path: &Path| std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()));
    let revision = Command::new("git")
        .arg("-C")
        .arg(checkout)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|e| format!("git: {e}"))?;
    let revision = String::from_utf8_lossy(&revision.stdout).trim().to_owned();
    if revision.len() != 40 {
        return Err(format!("{} is not a git checkout", checkout.display()));
    }
    let names = nicenames(&read(&checkout.join("_data/nicenames.yml"))?);
    let license = read(&checkout.join("LICENSE"))?;

    let mut features = BTreeMap::new();
    let dir = checkout.join("_features");
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        let Some(slug) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if slug.starts_with('_') || path.extension().is_none_or(|ext| ext != "md") {
            continue;
        }
        let text = read(&path)?;
        let feature = feature(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        features.insert(slug.to_owned(), feature);
    }

    // Columns in the order of nicenames.yml: each family, then each of its platforms.
    let mut columns = Vec::new();
    for (family, _) in &names.families {
        for (platform, _) in &names.platforms {
            let tested = features
                .values()
                .any(|(_, stats)| stats.contains_key(&(family.clone(), platform.clone())));
            if tested {
                columns.push((family.clone(), platform.clone()));
            }
        }
    }

    let mut out = String::new();
    writeln!(
        out,
        "# caniemail {revision}, compacted by compact-caniemail."
    )
    .unwrap();
    for line in license.lines() {
        writeln!(out, "# {line}").unwrap();
    }
    for (slug, label) in &names.families {
        writeln!(out, "family\t{slug}\t{label}").unwrap();
    }
    for (slug, label) in &names.platforms {
        writeln!(out, "platform\t{slug}\t{label}").unwrap();
    }
    let header: Vec<String> = columns.iter().map(|(f, p)| format!("{f}/{p}")).collect();
    writeln!(out, "revision\t{revision}").unwrap();
    writeln!(out, "clients\t{}", header.join("\t")).unwrap();
    for (slug, (title, stats)) in &features {
        let codes: String = columns
            .iter()
            .map(|column| stats.get(column).copied().unwrap_or('-'))
            .collect();
        writeln!(out, "{slug}\t{title}\t{codes}").unwrap();
    }
    Ok(out)
}

struct Names {
    families: Vec<(String, String)>,
    platforms: Vec<(String, String)>,
}

/// The `family` and `platform` sections of nicenames.yml, in file order.
fn nicenames(yaml: &str) -> Names {
    let mut names = Names {
        families: Vec::new(),
        platforms: Vec::new(),
    };
    let mut section = "";
    for line in yaml.lines() {
        if !line.starts_with(' ') && line.ends_with(':') {
            section = line.trim_end_matches(':');
            continue;
        }
        let Some((key, label)) = line.trim().split_once(':') else {
            continue;
        };
        let pair = (
            key.trim().to_owned(),
            label.trim().trim_matches('"').to_owned(),
        );
        match section {
            "family" => names.families.push(pair),
            "platform" => names.platforms.push(pair),
            _ => {}
        }
    }
    names
}

type Stats = BTreeMap<(String, String), char>;

/// The title and the latest support code per client and platform of one feature file.
fn feature(text: &str) -> Result<(String, Stats), String> {
    let front = text
        .strip_prefix("---")
        .and_then(|rest| rest.split_once("\n---"))
        .map(|(front, _)| front)
        .ok_or("no front matter")?;
    let title_line = front
        .lines()
        .find_map(|line| line.strip_prefix("title:"))
        .ok_or("no title")?;
    let title = match Tokens::new(title_line.trim()).next() {
        Some(Token::Text(title)) => title,
        _ => return Err("the title is not a string".into()),
    };
    let start = front.find("\nstats:").ok_or("no stats")? + "\nstats:".len();
    let mut tokens = Tokens::new(&front[start..]).peekable();
    let Value::Map(families) = value(&mut tokens)? else {
        return Err("stats is not a map".into());
    };
    let mut stats = Stats::new();
    for (family, platforms) in families {
        let Value::Map(platforms) = platforms else {
            return Err(format!("{family} is not a map"));
        };
        for (platform, versions) in platforms {
            let Value::Map(versions) = versions else {
                return Err(format!("{family}.{platform} is not a map"));
            };
            // Versions are listed oldest first, so the last one is the latest test.
            let Some((_, Value::Text(code))) = versions.last() else {
                return Err(format!("{family}.{platform} has no version"));
            };
            let code = code.chars().next().filter(|c| "yanu".contains(*c));
            let code = code.ok_or(format!("{family}.{platform}: unknown code"))?;
            stats.insert((family.clone(), platform), code);
        }
    }
    let title = title.replace('\t', " ");
    Ok((title, stats))
}

fn value(tokens: &mut std::iter::Peekable<Tokens<'_>>) -> Result<Value, String> {
    match tokens.next() {
        Some(Token::Text(text)) => Ok(Value::Text(text)),
        Some(Token::Open) => {
            let mut entries = Vec::new();
            loop {
                match tokens.next() {
                    Some(Token::Close) => return Ok(Value::Map(entries)),
                    Some(Token::Comma) => continue,
                    Some(Token::Text(key)) => {
                        if !matches!(tokens.next(), Some(Token::Colon)) {
                            return Err(format!("no colon after {key}"));
                        }
                        entries.push((key, value(tokens)?));
                    }
                    other => return Err(format!("unexpected {other:?}")),
                }
            }
        }
        other => Err(format!("unexpected {other:?}")),
    }
}

#[derive(Debug)]
enum Token {
    Open,
    Close,
    Comma,
    Colon,
    Text(String),
}

/// Tokens of a YAML flow map as caniemail writes them: quoted or bare keys, quoted values,
/// tabs and trailing commas.
struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Tokens<'a> {
    fn new(text: &'a str) -> Self {
        Self { rest: text }
    }
}

impl Iterator for Tokens<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        self.rest = self.rest.trim_start();
        let c = self.rest.chars().next()?;
        let single = match c {
            '{' => Some(Token::Open),
            '}' => Some(Token::Close),
            ',' => Some(Token::Comma),
            ':' => Some(Token::Colon),
            _ => None,
        };
        if let Some(token) = single {
            self.rest = &self.rest[1..];
            return Some(token);
        }
        if c == '"' {
            let mut text = String::new();
            let mut chars = self.rest[1..].char_indices();
            while let Some((at, c)) = chars.next() {
                match c {
                    '"' => {
                        self.rest = &self.rest[at + 2..];
                        return Some(Token::Text(text));
                    }
                    '\\' => text.extend(chars.next().map(|(_, c)| c)),
                    c => text.push(c),
                }
            }
            self.rest = "";
            return Some(Token::Text(text));
        }
        let end = self
            .rest
            .find(|c: char| c.is_whitespace() || "{},:\"".contains(c))
            .unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        Some(Token::Text(word.to_owned()))
    }
}
