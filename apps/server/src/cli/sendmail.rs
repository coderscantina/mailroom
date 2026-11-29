//! Sendmail mode: `mailroom sendmail`, or the binary called as `sendmail`. Reads one message
//! from stdin and submits it to the running server, so PHP's `mail()` and other tools that
//! pipe to sendmail land in Mailroom.

use std::process::ExitCode;

use mailroom_api::MessageSummary;
use tokio::io::AsyncReadExt as _;

use super::Remote;
use super::client::{Client, encode};

/// sendmail's exit codes from `sysexits.h`, which callers like PHP check.
const EX_USAGE: u8 = 64;
const EX_TEMPFAIL: u8 = 75;

const USAGE: &str = "\
usage: mailroom sendmail [-t] [-i] [-f sender] [--inbox name] [--url url] [--token-file path] [recipient ...]

Reads a message from stdin and stores it in Mailroom.
  -t                 also send to the To, Cc and Bcc addresses of the message
  -i, -oi            a line with a single dot does not end the message
  -f, -r <sender>    the envelope sender. Default: the From address
  --inbox <name>     the inbox. An X-Inbox header in the message wins. Default: default
  --url <url>        the server, default $MAILROOM_URL or http://127.0.0.1:8025
  --token-file <path> the access token, default $MAILROOM_TOKEN_FILE or $MAILROOM_TOKEN
Other -o, -B and -F options are accepted and ignored.";

/// The parsed command line.
#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    extract_recipients: bool,
    ignore_dots: bool,
    sender: Option<String>,
    inbox: Option<String>,
    url: Option<String>,
    token_file: Option<String>,
    recipients: Vec<String>,
    help: bool,
}

/// Runs sendmail mode with the arguments after the program name.
pub async fn run(args: Vec<String>) -> ExitCode {
    let options = match parse(args) {
        Ok(options) if options.help => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Ok(options) => options,
        Err(error) => {
            eprintln!("mailroom sendmail: {error}\n{USAGE}");
            return ExitCode::from(EX_USAGE);
        }
    };
    let mut raw = Vec::new();
    if let Err(error) = tokio::io::stdin().read_to_end(&mut raw).await {
        eprintln!("mailroom sendmail: cannot read the message from stdin: {error}");
        return ExitCode::from(EX_TEMPFAIL);
    }
    if !options.ignore_dots {
        raw.truncate(dot_end(&raw));
    }
    let mut recipients = options.recipients.clone();
    if options.extract_recipients {
        let headers = mailroom_mail::Mail::parse(&raw).ingest(&[]);
        for address in [&headers.to, &headers.cc, &headers.bcc]
            .into_iter()
            .flatten()
        {
            if !recipients.contains(&address.address) {
                recipients.push(address.address.clone());
            }
        }
    }
    if recipients.is_empty() {
        eprintln!(
            "mailroom sendmail: no recipients. Pass them as arguments, or -t to read them from the message"
        );
        return ExitCode::from(EX_USAGE);
    }
    match submit(&options, &recipients, raw).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mailroom sendmail: {error:#}");
            ExitCode::from(EX_TEMPFAIL)
        }
    }
}

async fn submit(options: &Options, recipients: &[String], raw: Vec<u8>) -> anyhow::Result<()> {
    let remote = Remote {
        url: options
            .url
            .clone()
            .or_else(|| std::env::var("MAILROOM_URL").ok())
            .unwrap_or_else(|| super::DEFAULT_URL.to_owned()),
        token_file: options
            .token_file
            .clone()
            .or_else(|| std::env::var("MAILROOM_TOKEN_FILE").ok())
            .map(Into::into),
    };
    let client = Client::new(&remote)?;
    let mut pairs: Vec<(&str, &str)> = Vec::new();
    if let Some(inbox) = &options.inbox {
        pairs.push(("inbox", inbox));
    }
    if let Some(sender) = &options.sender {
        pairs.push(("from", sender));
    }
    pairs.extend(recipients.iter().map(|to| ("to", to.as_str())));
    let query: Vec<String> = pairs
        .iter()
        .map(|(key, value)| format!("{key}={}", encode(value)))
        .collect();
    let path = format!("/api/messages?{}", query.join("&"));
    let _: MessageSummary = client.post_message(&path, raw).await?;
    Ok(())
}

/// Where the message ends without `-i`: before the first line that is a single dot.
fn dot_end(raw: &[u8]) -> usize {
    let mut start = 0;
    for line in raw.split_inclusive(|&byte| byte == b'\n') {
        let content = line.strip_suffix(b"\n").unwrap_or(line);
        let content = content.strip_suffix(b"\r").unwrap_or(content);
        if content == b"." {
            return start;
        }
        start += line.len();
    }
    raw.len()
}

fn parse(args: Vec<String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.into_iter();
    let value = |flag: &str, attached: &str, args: &mut std::vec::IntoIter<String>| match attached {
        "" => args.next().ok_or_else(|| format!("{flag} needs a value")),
        attached => Ok(attached.trim_start_matches('=').to_owned()),
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--" => {
                options.recipients.extend(args.by_ref());
                break;
            }
            "-h" | "--help" => options.help = true,
            "-oi" => options.ignore_dots = true,
            "-bm" => {}
            flag if flag.starts_with("--inbox") => {
                options.inbox = Some(value("--inbox", &flag[7..], &mut args)?);
            }
            flag if flag.starts_with("--url") => {
                options.url = Some(value("--url", &flag[5..], &mut args)?);
            }
            flag if flag.starts_with("--token-file") => {
                options.token_file = Some(value("--token-file", &flag[12..], &mut args)?);
            }
            flag if flag.starts_with("-f") || flag.starts_with("-r") => {
                options.sender = Some(value(&flag[..2], &flag[2..], &mut args)?);
            }
            flag if flag.starts_with("-F") => {
                value("-F", &flag[2..], &mut args)?;
            }
            flag if flag.starts_with("-o") || flag.starts_with("-B") => {}
            flag if flag.len() > 1 && flag[1..].chars().all(|c| c == 't' || c == 'i') => {
                options.extract_recipients |= flag.contains('t');
                options.ignore_dots |= flag.contains('i');
            }
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
            recipient => options.recipients.push(recipient.to_owned()),
        }
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn takes_the_flags_sendmail_callers_pass() {
        let options = parse(args(
            "-t -i -f app@shop.test -FShop -odi --inbox=shop bob@example.test",
        ))
        .unwrap();
        assert_eq!(
            options,
            Options {
                extract_recipients: true,
                ignore_dots: true,
                sender: Some("app@shop.test".into()),
                inbox: Some("shop".into()),
                recipients: vec!["bob@example.test".into()],
                ..Options::default()
            }
        );
        assert!(parse(args("-ti -oi")).unwrap().extract_recipients);
        assert!(parse(args("-bs")).is_err());
        assert_eq!(dot_end(b"Subject: x\r\n\r\nbody\r\n.\r\nafter"), 20);
    }
}
