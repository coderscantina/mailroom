//! Server-level resources: `GET /api/info`, `GET /healthz` and the token prompt.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

/// `GET /api/info`: what this server runs and holds. Never carries a secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Info {
    pub version: String,
    /// Short git sha of the build, `unknown` outside a checkout.
    pub git_sha: String,
    pub smtp: SmtpInfo,
    pub http: HttpInfo,
    pub data_dir: String,
    pub inbox_count: u32,
    pub message_count: u32,
    /// Bytes the database files take in the data dir.
    #[ts(type = "number")]
    pub db_bytes: u64,
    /// The release relay without its password, null when none is configured.
    pub relay: Option<RelayInfo>,
    /// The API needs a bearer token or the session cookie.
    pub token_required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct SmtpInfo {
    /// The bound address, such as `127.0.0.1:1025`.
    pub addr: String,
    /// An SMTP auth file is configured, so unknown credentials are refused.
    pub auth: bool,
    pub tls: TlsMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct HttpInfo {
    pub addr: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum TlsMode {
    None,
    Starttls,
    Implicit,
}

/// The release relay from `config.toml`. The password is never part of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct RelayInfo {
    pub host: String,
    pub port: u16,
    pub tls: TlsMode,
    pub username: Option<String>,
    /// Recipient patterns a release has to pass, `*` for any run of characters. Empty blocks
    /// every release.
    pub allowed_recipients: Vec<String>,
    /// The `From` a release sends when the request names none. Null keeps the message's own.
    pub from: Option<String>,
    /// The subject prefix a release adds when the request names none.
    pub subject_prefix: Option<String>,
}

/// `POST /api/session`: the token the UI prompt asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct SessionRequest {
    pub token: String,
}

/// `GET /healthz`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Health {
    pub status: HealthStatus,
    pub version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum HealthStatus {
    /// SQLite answers reads.
    Ok,
    /// A read failed; sent with 503.
    Unavailable,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn info_round_trips() {
        let example = json!({
            "version": "26.12.1",
            "git_sha": "f2ee1f9",
            "smtp": { "addr": "127.0.0.1:1025", "auth": false, "tls": "none" },
            "http": { "addr": "127.0.0.1:8025" },
            "data_dir": "/tmp/mailroom",
            "inbox_count": 3,
            "message_count": 120,
            "db_bytes": 4096,
            "relay": {
                "host": "smtp.example.test", "port": 587, "tls": "starttls", "username": null,
                "allowed_recipients": ["*@example.test"], "from": null, "subject_prefix": null
            },
            "token_required": false
        });
        let info: Info = serde_json::from_value(example.clone()).unwrap();
        assert_eq!(serde_json::to_value(&info).unwrap(), example);
    }
}
