//! `mailroom serve` as a real process on free ports, for the MCP and CLI tests, and the
//! binary's client commands run against it.
#![allow(dead_code)]

use std::io::{BufRead as _, BufReader};
use std::net::SocketAddr;
use std::process::{Child, Command, Output, Stdio};

use mailroom_server::cli::Remote;
use mailroom_server::cli::client::Client;

pub const BIN: &str = env!("CARGO_BIN_EXE_mailroom");

pub struct Live {
    pub smtp: SocketAddr,
    pub url: String,
    pub client: Client,
    pub data_dir: tempfile::TempDir,
    process: Child,
}

impl Live {
    /// Starts the server on a fresh data dir and reads its addresses from the log.
    pub fn start() -> Self {
        Self::start_with_config("")
    }

    /// Like `start`, with `config` as the server's `config.toml`.
    pub fn start_with_config(config: &str) -> Self {
        Self::spawn(config, None)
    }

    /// Like `start`, with an access token the server reads from a file. `client` sends it.
    pub fn start_with_token(token: &str) -> Self {
        Self::spawn("", Some(token))
    }

    fn spawn(config: &str, token: Option<&str>) -> Self {
        let data_dir = tempfile::tempdir().unwrap();
        let config_file = data_dir.path().join("config.toml");
        std::fs::write(&config_file, config).unwrap();
        let token_file = token.map(|token| {
            let file = data_dir.path().join("token");
            std::fs::write(&file, token).unwrap();
            file
        });
        let mut command = Command::new(BIN);
        command
            .args(["serve", "--disk-reserve", "0", "--config"])
            .arg(&config_file)
            .arg("--data-dir")
            .arg(data_dir.path())
            .args(["--smtp-bind", "127.0.0.1:0", "--http-bind", "127.0.0.1:0"])
            .env("MAILROOM_LOG", "info")
            .env_remove("MAILROOM_CONFIG")
            .env_remove("MAILROOM_TOKEN")
            .env_remove("MAILROOM_TOKEN_FILE")
            .stderr(Stdio::piped());
        if let Some(file) = &token_file {
            command.arg("--token-file").arg(file);
        }
        let mut process = command.spawn().unwrap();
        let mut log = BufReader::new(process.stderr.take().unwrap())
            .lines()
            .map_while(Result::ok);
        let (mut smtp, mut http) = (None, None);
        for line in log.by_ref() {
            if let Some((_, addr)) = line.split_once("SMTP listening on ") {
                smtp = Some(addr.trim().parse().unwrap());
            }
            if let Some((_, url)) = line.split_once("HTTP listening on ") {
                http = Some(url.trim().to_owned());
            }
            if smtp.is_some() && http.is_some() {
                break;
            }
        }
        // Keeps reading, so the server never writes its log into a closed pipe.
        std::thread::spawn(move || log.for_each(drop));
        let url = http.expect("the server logs its HTTP address");
        let client = Client::new(&Remote {
            url: url.clone(),
            token_file,
        })
        .unwrap();
        Self {
            smtp: smtp.expect("the server logs its SMTP address"),
            url,
            client,
            data_dir,
            process,
        }
    }

    /// A client command of the binary against this server, with `stdin` piped in.
    pub fn run(&self, args: &[&str], stdin: &[u8]) -> Output {
        run(
            Command::new(BIN).args(args).env("MAILROOM_URL", &self.url),
            stdin,
        )
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// Runs `command` to the end with `stdin` piped in.
pub fn run(command: &mut Command, stdin: &[u8]) -> Output {
    let mut child = command
        .env_remove("MAILROOM_TOKEN")
        .env_remove("MAILROOM_TOKEN_FILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    std::io::Write::write_all(&mut input, stdin).unwrap();
    drop(input);
    child.wait_with_output().unwrap()
}
