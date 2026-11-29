//! Parses every fixture in `fixtures/mail` as a file would be ingested (no SMTP session) and
//! compares the result with its `.expect.json`, extraction included.

use std::path::{Path, PathBuf};

use mailroom_mail::{Attachment, Mail, Part, merge_tags};
use serde_json::{Value, json};

fn fixtures() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mail");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "eml"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 50, "the corpus has 50 fixtures");
    files
}

fn part_json(part: &Part) -> Value {
    json!({
        "part": part.part,
        "content_type": part.content_type,
        "charset": part.charset,
        "disposition": part.disposition.map(|d| d.as_str()),
        "filename": part.filename,
        "content_id": part.content_id,
        "size": part.size,
        "sha256": part.sha256,
        "children": part.children.iter().map(part_json).collect::<Vec<_>>(),
    })
}

fn attachment_json(attachment: &Attachment) -> Value {
    json!({
        "part": attachment.part,
        "filename": attachment.filename,
        "content_type": attachment.content_type,
        "content_id": attachment.content_id,
        "inline": attachment.inline,
        "size": attachment.size,
        "sha256": attachment.sha256,
    })
}

/// The expectation without its schema version and description.
fn expected(path: &Path) -> Value {
    let text = std::fs::read_to_string(path.with_extension("expect.json")).unwrap();
    let mut expect: Value = serde_json::from_str(&text).unwrap();
    let fields = expect.as_object_mut().unwrap();
    for key in ["schema", "description"] {
        fields.remove(key);
    }
    expect
}

fn actual(raw: &[u8]) -> Value {
    let mail = Mail::parse(raw);
    let ingest = mail.ingest(&[]);
    let (parts, attachments) = mail.structure();
    let inbox = ingest
        .x_inbox
        .as_ref()
        .map_or("default", |name| name.as_str());
    // Fixtures are ingested with plus-address tags on and no tag rules.
    let tags = merge_tags([&ingest.plus_tags[..], &ingest.header_tags]);
    json!({
        "summary": {
            "inbox": inbox,
            "date": ingest.date.map(|date| date.to_string().replace(".000Z", "Z")),
            "message_id": ingest.message_id,
            "from": ingest.from,
            "to": ingest.to,
            "cc": ingest.cc,
            "bcc": ingest.bcc,
            "reply_to": ingest.reply_to,
            "subject": ingest.subject,
            "snippet": ingest.snippet,
            "size": raw.len(),
            "attachment_count": ingest.attachment_count,
            "has_html": ingest.has_html,
            "tags": tags,
            "link_count": ingest.extracted.links.len(),
            "code_count": ingest.extracted.codes.len(),
        },
        "body": { "text_part": mail.text_part(), "html_part": mail.html_part() },
        "parts": part_json(&parts),
        "attachments": attachments.iter().map(attachment_json).collect::<Vec<_>>(),
        "links": ingest.extracted.links,
        "codes": ingest.extracted.codes,
        "parse_error": mail.parse_error().map(|error| error.code()),
    })
}

#[test]
fn every_fixture_parses_to_its_expectation() {
    let mut failures = Vec::new();
    for path in fixtures() {
        let raw = std::fs::read(&path).unwrap();
        let (actual, expected) = (actual(&raw), expected(&path));
        if actual != expected {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            for key in [
                "summary",
                "body",
                "parts",
                "attachments",
                "links",
                "codes",
                "parse_error",
            ] {
                if actual[key] != expected[key] {
                    failures.push(format!(
                        "{name}: {key}\n  expected {}\n  actual   {}",
                        expected[key], actual[key]
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Code precision and recall over the corpus, by value per fixture, printed for the
/// milestone 05 report. Every expected code found and nothing else is 1.0 and 1.0.
#[test]
fn code_precision_and_recall() {
    let (mut found, mut expected_total, mut correct) = (0usize, 0usize, 0usize);
    for path in fixtures() {
        let raw = std::fs::read(&path).unwrap();
        let actual = Mail::parse(&raw).ingest(&[]).extracted.codes;
        let expect = expected(&path)["codes"].as_array().unwrap().clone();
        let expected: Vec<&str> = expect
            .iter()
            .map(|code| code["value"].as_str().unwrap())
            .collect();
        found += actual.len();
        expected_total += expected.len();
        correct += actual
            .iter()
            .filter(|code| expected.contains(&code.value.as_str()))
            .count();
    }
    let precision = correct as f64 / found.max(1) as f64;
    let recall = correct as f64 / expected_total.max(1) as f64;
    println!(
        "codes: {found} found, {expected_total} expected, {correct} correct, precision {precision:.2}, recall {recall:.2}"
    );
    assert_eq!((precision, recall), (1.0, 1.0));
}
