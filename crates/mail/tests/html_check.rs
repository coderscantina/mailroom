//! The HTML check of every fixture with an HTML body against its stored report in
//! `tests/html-check/<fixture>.json`. After a deliberate change to the check or the
//! caniemail data, `MAILROOM_BLESS=1 cargo test -p mailroom-mail --test html_check` rewrites
//! the reports; review their diff before committing it.

use std::path::Path;

use mailroom_mail::Mail;
use mailroom_mail::check::html_check;

#[test]
fn each_fixture_matches_its_stored_report() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let reports = root.join("tests/html-check");
    let bless = std::env::var_os("MAILROOM_BLESS").is_some();
    let mut fixtures: Vec<_> = std::fs::read_dir(root.join("../../fixtures/mail"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "eml"))
        .collect();
    fixtures.sort();
    let mut checked = 0;
    let mut mismatched = Vec::new();
    for fixture in &fixtures {
        let stem = fixture.file_stem().unwrap().to_str().unwrap();
        let report_path = reports.join(format!("{stem}.json"));
        let raw = std::fs::read(fixture).unwrap();
        let mail = Mail::parse(&raw);
        let Some(html) = mail.html() else {
            assert!(
                !report_path.exists(),
                "{stem} has no HTML body but a report"
            );
            continue;
        };
        checked += 1;
        let report = serde_json::to_string_pretty(&html_check(&html)).unwrap() + "\n";
        if bless {
            std::fs::create_dir_all(&reports).unwrap();
            std::fs::write(&report_path, &report).unwrap();
        } else if std::fs::read_to_string(&report_path).ok().as_deref() != Some(report.as_str()) {
            mismatched.push(stem.to_owned());
        }
    }
    assert_eq!(checked, 26, "fixtures with an HTML body");
    assert!(mismatched.is_empty(), "reports differ for {mismatched:?}");
}
