//! Sets `MAILROOM_VERSION` (the crate version) and `MAILROOM_GIT_SHA` for `--version` and
//! `GET /api/info`. The release build passes `MAILROOM_GIT_SHA`. Without it the sha comes
//! from `git rev-parse`, and is `unknown` outside a checkout. Local builds only refresh it
//! when build.rs reruns, so treat a local sha as a hint. It also reruns when the web build
//! appears, so the embedded UI follows it.

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=MAILROOM_GIT_SHA");
    // rust-embed tracks the files it embedded, but not a dist that appears later. Watching a
    // missing path would rerun on every build, so watch the web app until dist exists.
    if std::path::Path::new("../web/dist").exists() {
        println!("cargo:rerun-if-changed=../web/dist");
    } else {
        println!("cargo:rerun-if-changed=../web");
    }
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let sha = std::env::var("MAILROOM_GIT_SHA")
        .ok()
        .filter(|sha| !sha.is_empty())
        .or_else(git_sha)
        .unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=MAILROOM_VERSION={version}");
    println!("cargo:rustc-env=MAILROOM_GIT_SHA={sha}");
}

fn git_sha() -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--short=7", "HEAD"])
        .output()
        .ok()?;
    let sha = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !sha.is_empty()).then_some(sha)
}
