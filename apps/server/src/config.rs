//! Settings: command-line flags, their `MAILROOM_*` environment variables, and
//! `~/.config/mailroom/config.toml`. A flag wins over the environment, the environment over
//! the file, and the file over the built-in default. Secrets never come from the file.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context as _;
use clap::parser::ValueSource;
use clap::{ArgMatches, Args, CommandFactory as _, FromArgMatches as _, Parser, Subcommand};
use mailroom_api::TlsMode;
use serde::Deserialize;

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

// Parsed once per process, so the size of `Serve` costs nothing worth a box.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Runs the SMTP listener, the HTTP server and the UI.
    Serve(ServeArgs),
    /// Relays MCP between stdio and a running server, for agents that start a process.
    Mcp(crate::cli::McpArgs),
    /// Reads a message from stdin and submits it, like sendmail. Also runs when the binary is
    /// called `sendmail`. Takes `-t`, `-i`, `-f <sender>`, `--inbox <name>` and recipients.
    #[command(disable_help_flag = true)]
    Sendmail(crate::cli::SendmailArgs),
    /// Waits for mail in an inbox and prints it, or just its code or link.
    Wait(crate::cli::WaitArgs),
    /// Lists messages, newest first.
    List(crate::cli::ListArgs),
    /// Stores .eml files, folders of them and mbox files, through the server or offline.
    Ingest(crate::cli::IngestArgs),
    /// Writes an inbox as mbox or as a folder of .eml files, through the server or offline.
    Export(crate::cli::ExportArgs),
}

impl Cli {
    /// Reads the process arguments and the environment, then `config.toml`. Prints the
    /// message and exits on a bad flag, as `clap` does.
    pub fn load() -> anyhow::Result<Self> {
        Self::from_matches(&Self::command().get_matches())
    }

    fn from_matches(matches: &ArgMatches) -> anyhow::Result<Self> {
        let mut cli = Self::from_arg_matches(matches)?;
        if let (Command::Serve(args), Some(("serve", matches))) =
            (&mut cli.command, matches.subcommand())
        {
            args.apply_config_file(matches)?;
        }
        Ok(cli)
    }
}

#[derive(Debug, Clone, Args)]
pub struct ServeArgs {
    /// Settings file. Defaults to `~/.config/mailroom/config.toml`, which may be missing.
    #[arg(long, env = "MAILROOM_CONFIG")]
    pub config: Option<PathBuf>,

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

    /// Most recipients one message may have. Past it, RCPT answers SMTP 452.
    #[arg(long, env = "MAILROOM_MAX_RECIPIENTS", default_value_t = 100)]
    pub max_recipients: usize,

    /// Free disk the data dir keeps. Below it, ingest answers SMTP 452.
    #[arg(long, env = "MAILROOM_DISK_RESERVE", default_value = "1GB", value_parser = parse_size)]
    pub disk_reserve: u64,

    /// File with the access token. Required to bind to a non-loopback address.
    #[arg(long, env = "MAILROOM_TOKEN_FILE")]
    pub token_file: Option<PathBuf>,

    /// Host name a reverse proxy forwards in `Host`, such as `mail.example.test`. Repeat the
    /// flag or separate names with commas. Needs an access token.
    #[arg(long, env = "MAILROOM_ALLOW_HOST", value_delimiter = ',')]
    pub allow_host: Vec<String>,

    /// File with the SMTP logins, one `username:hash` or `username:hash:inbox` per line. The
    /// hash comes from `htpasswd -nB`, or is `{PLAIN}password` for CRAM-MD5. With it, mail
    /// needs a login.
    #[arg(long, env = "MAILROOM_SMTP_AUTH_FILE")]
    pub smtp_auth_file: Option<PathBuf>,

    /// Lets AUTH PLAIN and LOGIN send auth file passwords over a connection without TLS.
    #[arg(long, env = "MAILROOM_SMTP_AUTH_ALLOW_INSECURE")]
    pub smtp_auth_allow_insecure: bool,

    /// TLS on the SMTP listener: `starttls` offers the upgrade, `implicit` starts every
    /// connection with the handshake.
    #[arg(long, env = "MAILROOM_SMTP_TLS", value_enum, default_value = "none")]
    pub smtp_tls: TlsMode,

    /// PEM certificate chain for SMTP TLS, with `--smtp-tls-key`. Without the two, a
    /// self-signed certificate is made in the data dir on first use.
    #[arg(long, env = "MAILROOM_SMTP_TLS_CERT")]
    pub smtp_tls_cert: Option<PathBuf>,

    /// PEM private key for `--smtp-tls-cert`.
    #[arg(long, env = "MAILROOM_SMTP_TLS_KEY")]
    pub smtp_tls_key: Option<PathBuf>,
    /// The release relay, from the `[relay]` table of `config.toml` only.
    #[arg(skip)]
    pub relay: Option<RelayConfig>,
}

/// `[relay]` in `config.toml`: where a release sends mail. The password is never part of it:
/// it comes from `password_file` or `MAILROOM_RELAY_PASSWORD`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelayConfig {
    pub host: String,
    /// Defaults to 25 without TLS, 587 for STARTTLS and 465 for implicit TLS.
    pub port: Option<u16>,
    /// `none`, `starttls` (the default) or `implicit`.
    #[serde(default = "starttls")]
    pub tls: TlsMode,
    /// `plain` (the default) or `login`. Only used with a username.
    #[serde(default)]
    pub auth: RelayAuth,
    pub username: Option<String>,
    /// File holding the password. Without it, `MAILROOM_RELAY_PASSWORD` is used.
    pub password_file: Option<PathBuf>,
    /// Recipient patterns a release has to pass, `*` for any run of characters, such as
    /// `*@example.test`. Empty blocks every release; `["*"]` lets every recipient through.
    #[serde(default)]
    pub allowed_recipients: Vec<String>,
    /// The `From` a release sends when the request names none.
    pub from: Option<String>,
    /// The subject prefix a release adds when the request names none.
    pub subject_prefix: Option<String>,
}

impl RelayConfig {
    pub fn port(&self) -> u16 {
        self.port.unwrap_or(match self.tls {
            TlsMode::None => 25,
            TlsMode::Starttls => 587,
            TlsMode::Implicit => 465,
        })
    }
}

fn starttls() -> TlsMode {
    TlsMode::Starttls
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayAuth {
    #[default]
    Plain,
    Login,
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

    /// Fills in every setting the file has and neither a flag nor the environment set.
    fn apply_config_file(&mut self, matches: &ArgMatches) -> anyhow::Result<()> {
        let (path, required) = match &self.config {
            Some(path) => (path.clone(), true),
            None => match directories::BaseDirs::new() {
                Some(base) => (base.home_dir().join(".config/mailroom/config.toml"), false),
                None => return Ok(()),
            },
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if !required && error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(());
            }
            Err(error) => anyhow::bail!("cannot read {}: {error}", path.display()),
        };
        let file = FileConfig::parse(&text).with_context(|| format!("in {}", path.display()))?;
        let unset = |id: &str| {
            !matches!(
                matches.value_source(id),
                Some(ValueSource::CommandLine | ValueSource::EnvVariable)
            )
        };
        fn fill<T>(target: &mut T, value: Option<T>, unset: bool) {
            if let Some(value) = value.filter(|_| unset) {
                *target = value;
            }
        }
        fill(
            &mut self.data_dir,
            file.data_dir.map(Some),
            unset("data_dir"),
        );
        fill(&mut self.smtp_bind, file.smtp_bind, unset("smtp_bind"));
        fill(&mut self.http_bind, file.http_bind, unset("http_bind"));
        fill(&mut self.web_dir, file.web_dir.map(Some), unset("web_dir"));
        fill(
            &mut self.token_file,
            file.token_file.map(Some),
            unset("token_file"),
        );
        self.relay = file.relay;
        fill(&mut self.allow_host, file.allow_host, unset("allow_host"));
        fill(
            &mut self.max_recipients,
            file.max_recipients,
            unset("max_recipients"),
        );
        fill(
            &mut self.smtp_auth_file,
            file.smtp_auth_file.map(Some),
            unset("smtp_auth_file"),
        );
        fill(
            &mut self.smtp_auth_allow_insecure,
            file.smtp_auth_allow_insecure,
            unset("smtp_auth_allow_insecure"),
        );
        fill(&mut self.smtp_tls, file.smtp_tls, unset("smtp_tls"));
        fill(
            &mut self.smtp_tls_cert,
            file.smtp_tls_cert.map(Some),
            unset("smtp_tls_cert"),
        );
        fill(
            &mut self.smtp_tls_key,
            file.smtp_tls_key.map(Some),
            unset("smtp_tls_key"),
        );
        let size = |size: Option<FileSize>| size.map(FileSize::bytes).transpose();
        fill(
            &mut self.max_message_size,
            size(file.max_message_size)?,
            unset("max_message_size"),
        );
        fill(
            &mut self.disk_reserve,
            size(file.disk_reserve)?,
            unset("disk_reserve"),
        );
        Ok(())
    }
}

/// The keys `config.toml` may set. They carry the names of the flags, with `_` for `-`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileConfig {
    data_dir: Option<PathBuf>,
    smtp_bind: Option<SocketAddr>,
    http_bind: Option<SocketAddr>,
    web_dir: Option<PathBuf>,
    max_message_size: Option<FileSize>,
    max_recipients: Option<usize>,
    disk_reserve: Option<FileSize>,
    token_file: Option<PathBuf>,
    allow_host: Option<Vec<String>>,
    relay: Option<RelayConfig>,
    smtp_auth_file: Option<PathBuf>,
    smtp_auth_allow_insecure: Option<bool>,
    smtp_tls: Option<TlsMode>,
    smtp_tls_cert: Option<PathBuf>,
    smtp_tls_key: Option<PathBuf>,
}

impl FileConfig {
    fn parse(text: &str) -> anyhow::Result<Self> {
        let table: toml::Table = text.parse()?;
        if let Some(key) = secret_key(&table) {
            anyhow::bail!(
                "`{key}` looks like a secret, and secrets are never read from config.toml. \
                 Pass it through the environment or a file, such as MAILROOM_TOKEN or --token-file"
            );
        }
        Ok(table.try_into()?)
    }
}

/// The first key at any depth that names a token, a password or a secret, except keys that
/// point at a file.
fn secret_key(table: &toml::Table) -> Option<&str> {
    table.iter().find_map(|(key, value)| {
        let name = key.to_ascii_lowercase();
        let names_secret = ["token", "password", "secret"]
            .iter()
            .any(|word| name.contains(word));
        if names_secret && !name.ends_with("_file") {
            return Some(key.as_str());
        }
        value.as_table().and_then(secret_key)
    })
}

/// A size in the file: a number of bytes, or text with a unit like `"25MB"`.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum FileSize {
    Bytes(u64),
    Text(String),
}

impl FileSize {
    fn bytes(self) -> anyhow::Result<u64> {
        match self {
            Self::Bytes(bytes) => Ok(bytes),
            Self::Text(text) => parse_size(&text).map_err(anyhow::Error::msg),
        }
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
        let Command::Serve(args) = cli.command else {
            unreachable!("parsed serve")
        };
        assert_eq!(args.smtp_bind.to_string(), "127.0.0.1:1025");
        assert_eq!(args.http_bind.to_string(), "127.0.0.1:8025");
        assert_eq!(args.max_message_size, 25 * 1024 * 1024);
        assert_eq!(args.disk_reserve, 1 << 30);
        assert_eq!(args.max_recipients, 100);
    }

    fn load(args: &[&str]) -> anyhow::Result<ServeArgs> {
        let matches = Cli::command().try_get_matches_from(args)?;
        match Cli::from_matches(&matches)?.command {
            Command::Serve(args) => Ok(args),
            other => anyhow::bail!("not serve: {other:?}"),
        }
    }

    fn config_file(text: &str) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        (dir, path.to_string_lossy().into_owned())
    }

    #[test]
    fn the_config_file_fills_in_what_flags_leave_unset() {
        let (_dir, path) = config_file(
            "data_dir = \"/var/mail-data\"\nsmtp_bind = \"127.0.0.1:2525\"\n\
             http_bind = \"127.0.0.1:9025\"\nmax_message_size = \"1MB\"\n\
             disk_reserve = 4096\nmax_recipients = 5\nallow_host = [\"mail.example.test\"]\n",
        );
        let args = load(&[
            "mailroom",
            "serve",
            "--config",
            &path,
            "--http-bind",
            "127.0.0.1:7025",
        ])
        .unwrap();
        assert_eq!(args.data_dir, Some(PathBuf::from("/var/mail-data")));
        assert_eq!(args.smtp_bind.to_string(), "127.0.0.1:2525");
        // The flag wins over the file.
        assert_eq!(args.http_bind.to_string(), "127.0.0.1:7025");
        assert_eq!(args.max_message_size, 1 << 20);
        assert_eq!((args.disk_reserve, args.max_recipients), (4096, 5));
        assert_eq!(args.allow_host, ["mail.example.test"]);
    }

    #[test]
    fn smtp_auth_and_tls_come_from_flags_or_the_config_file_as_paths() {
        let (_dir, path) = config_file(
            "smtp_auth_file = \"/etc/mailroom/smtp-users\"\nsmtp_tls = \"starttls\"\n\
             smtp_tls_cert = \"/etc/mailroom/cert.pem\"\nsmtp_tls_key = \"/etc/mailroom/key.pem\"\n\
             smtp_auth_allow_insecure = true\n",
        );
        let args = load(&[
            "mailroom",
            "serve",
            "--config",
            &path,
            "--smtp-tls",
            "implicit",
        ])
        .unwrap();
        assert_eq!(
            args.smtp_auth_file,
            Some(PathBuf::from("/etc/mailroom/smtp-users"))
        );
        assert_eq!(args.smtp_tls, TlsMode::Implicit);
        assert_eq!(
            args.smtp_tls_key,
            Some(PathBuf::from("/etc/mailroom/key.pem"))
        );
        assert!(args.smtp_auth_allow_insecure);
        // Off unless asked for.
        let args = load(&["mailroom", "serve", "--config", "/dev/null"]).unwrap();
        assert_eq!(args.smtp_tls, TlsMode::None);
        assert!(args.smtp_auth_file.is_none() && !args.smtp_auth_allow_insecure);
    }

    #[test]
    fn the_config_file_is_checked() {
        let fails = |text: &str| {
            let (_dir, path) = config_file(text);
            format!(
                "{:#}",
                load(&["mailroom", "serve", "--config", &path]).unwrap_err()
            )
        };
        assert!(fails("smtp_port = 25").contains("unknown field `smtp_port`"));
        assert!(fails("max_message_size = \"5x\"").contains("unknown unit"));
        // Secrets are refused, wherever they sit. A path to a secret is fine.
        assert!(fails("token = \"hunter2\"").contains("never read from config.toml"));
        assert!(
            fails("[relay]\npassword = \"hunter2\"").contains("`password` looks like a secret")
        );
        let (_dir, path) = config_file("token_file = \"/run/secrets/mailroom\"");
        let args = load(&["mailroom", "serve", "--config", &path]).unwrap();
        assert_eq!(
            args.token_file,
            Some(PathBuf::from("/run/secrets/mailroom"))
        );
        let (_dir, path) = config_file(
            "[relay]\nhost = \"smtp.example.test\"\nusername = \"qa\"\n\
             password_file = \"/run/secrets/relay\"\nallowed_recipients = [\"*@example.test\"]\n",
        );
        let relay = load(&["mailroom", "serve", "--config", &path])
            .unwrap()
            .relay
            .unwrap();
        assert_eq!((relay.port(), relay.tls), (587, TlsMode::Starttls));
        assert_eq!(
            relay.password_file,
            Some(PathBuf::from("/run/secrets/relay"))
        );
        // A named file has to exist. The default one may be missing.
        assert!(load(&["mailroom", "serve", "--config", "/nonexistent/config.toml"]).is_err());
    }
}
