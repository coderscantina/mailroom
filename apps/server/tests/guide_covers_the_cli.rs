//! `docs/guide/config.md` has to name every command, long flag and `MAILROOM_*` variable that
//! `mailroom --help` and each subcommand's `--help` print, so a new flag fails this test until
//! the guide documents it.

use std::collections::BTreeSet;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_mailroom");
const GUIDE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/guide/config.md");

fn help(args: &[&str]) -> String {
    let out = Command::new(BIN)
        .args(args)
        .arg("--help")
        .env_remove("MAILROOM_CONFIG")
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?} --help: {out:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// The subcommand names in the `Commands:` list of `mailroom --help`, without `help`.
fn commands(top_help: &str) -> Vec<String> {
    top_help
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| *name != "help")
        .map(str::to_owned)
        .collect()
}

/// Every `--long-flag` and `MAILROOM_*` name in a help text.
fn names(help: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for word in help.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
        let long_flag = word.starts_with("--") && word.len() > 2;
        if (long_flag || word.starts_with("MAILROOM_")) && !matches!(word, "--help" | "--version") {
            found.insert(word.to_owned());
        }
    }
    found
}

#[test]
fn the_config_guide_names_every_command_flag_and_variable() {
    let guide = std::fs::read_to_string(GUIDE).unwrap();
    let top = help(&[]);
    let commands = commands(&top);
    assert!(commands.len() >= 7, "found no commands in: {top}");

    let mut missing = Vec::new();
    for command in &commands {
        if !guide.contains(&format!("mailroom {command}")) {
            missing.push(format!("command `mailroom {command}`"));
        }
        for name in names(&help(&[command])) {
            if !guide.contains(&name) {
                missing.push(format!("`{name}` of `mailroom {command}`"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "docs/guide/config.md does not mention: {missing:#?}"
    );
}
