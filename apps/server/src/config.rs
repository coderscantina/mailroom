//! Command-line flags and their `MAILROOM_*` environment variables.

use std::net::SocketAddr;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "mailroom",
    version = concat!(env!("MAILROOM_VERSION"), " (", env!("MAILROOM_GIT_SHA"), ")"),
    about = "Local mail testing: captures SMTP mail into project inboxes"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Runs the SMTP listener, the HTTP server and the UI.
    Serve(ServeArgs),
}

#[derive(Debug, Clone, Args)]
pub struct ServeArgs {
    /// Data directory. Defaults to the per-user data dir, such as
    /// `~/Library/Application Support/mailroom` on macOS.
    #[arg(long, env = "MAILROOM_DATA_DIR")]
    pub data_dir: Option<PathBuf>,

    /// Address the SMTP listener binds to.
    #[arg(long, env = "MAILROOM_SMTP_BIND", default_value = "127.0.0.1:1025")]
    pub smtp_bind: SocketAddr,

    /// Address the HTTP server binds to.
    #[arg(long, env = "MAILROOM_HTTP_BIND", default_value = "127.0.0.1:8025")]
    pub http_bind: SocketAddr,

    /// Serves the web app from this directory instead of the embedded build, for Vite work.
    #[arg(long, env = "MAILROOM_WEB_DIR")]
    pub web_dir: Option<PathBuf>,

    /// Largest message accepted, in bytes or with a unit: `25MB`, `512k`. Units are powers of 1,024.
    #[arg(long, env = "MAILROOM_MAX_MESSAGE_SIZE", default_value = "25MB", value_parser = parse_size)]
    pub max_message_size: u64,

    /// Free disk the data dir keeps. Below it, ingest answers SMTP 452.
    #[arg(long, env = "MAILROOM_DISK_RESERVE", default_value = "1GB", value_parser = parse_size)]
    pub disk_reserve: u64,

    /// File with the access token. Required to bind to a non-loopback address.
    #[arg(long, env = "MAILROOM_TOKEN_FILE")]
    pub token_file: Option<PathBuf>,
}

impl ServeArgs {
    /// `--data-dir`, or the per-user data dir from the `directories` crate.
    pub fn resolved_data_dir(&self) -> anyhow::Result<PathBuf> {
        if let Some(dir) = &self.data_dir {
            return Ok(dir.clone());
        }
        let base = directories::BaseDirs::new()
            .ok_or_else(|| anyhow::anyhow!("no home directory found; pass --data-dir"))?;
        Ok(base.data_dir().join("mailroom"))
    }
}

/// A byte count: a whole number with an optional `b`, `k`/`kb`, `m`/`mb` or `g`/`gb`,
/// case-insensitive, in powers of 1,024 like the search language's sizes.
fn parse_size(raw: &str) -> Result<u64, String> {
    let lower = raw.trim().to_ascii_lowercase();
    let split = lower
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(lower.len());
    let (digits, unit) = lower.split_at(split);
    let multiplier: u64 = match unit.trim() {
        "" | "b" => 1,
        "k" | "kb" => 1 << 10,
        "m" | "mb" => 1 << 20,
        "g" | "gb" => 1 << 30,
        other => return Err(format!("unknown unit {other:?}, use k, m or g")),
    };
    digits
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(multiplier))
        .ok_or_else(|| format!("{raw:?} is not a size like 25MB"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_parse_with_binary_units() {
        assert_eq!(parse_size("25MB"), Ok(25 * 1024 * 1024));
        assert_eq!(parse_size("512k"), Ok(512 * 1024));
        assert_eq!(parse_size("1 GB"), Ok(1 << 30));
        assert_eq!(parse_size("1000"), Ok(1000));
        assert!(parse_size("5x").is_err());
        assert!(parse_size("MB").is_err());
    }

    #[test]
    fn serve_defaults_match_the_briefing() {
        let cli = Cli::try_parse_from(["mailroom", "serve"]).unwrap();
        let Command::Serve(args) = cli.command;
        assert_eq!(args.smtp_bind.to_string(), "127.0.0.1:1025");
        assert_eq!(args.http_bind.to_string(), "127.0.0.1:8025");
        assert_eq!(args.max_message_size, 25 * 1024 * 1024);
        assert_eq!(args.disk_reserve, 1 << 30);
    }
}
