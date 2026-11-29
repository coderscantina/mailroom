use std::process::ExitCode;

use mailroom_server::cli;
use mailroom_server::config::{Cli, Command};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_env("MAILROOM_LOG")
                .unwrap_or_else(|_| EnvFilter::new("info,rmcp=warn")),
        )
        .with_writer(std::io::stderr)
        // A closed stderr (a detached shell, a closed pipe) must not take the server down.
        .log_internal_errors(false)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .init();

    if std::env::args_os()
        .next()
        .is_some_and(|program| called_as_sendmail(&program))
    {
        return cli::sendmail(std::env::args().skip(1).collect()).await;
    }
    let result = match Cli::load() {
        Ok(Cli {
            command: Command::Serve(args),
        }) => mailroom_server::serve(args).await,
        Ok(Cli { command }) => return cli::run(command).await,
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Installed or linked as `sendmail`, or as `mailroom-sendmail` (the name the Homebrew formula
/// links), the binary is sendmail.
fn called_as_sendmail(program: &std::ffi::OsStr) -> bool {
    std::path::Path::new(program)
        .file_stem()
        .is_some_and(|stem| stem == "sendmail" || stem == "mailroom-sendmail")
}

#[cfg(test)]
mod tests {
    use super::called_as_sendmail;

    #[test]
    fn sendmail_mode_answers_to_both_link_names() {
        for program in ["/usr/sbin/sendmail", "/opt/homebrew/bin/mailroom-sendmail"] {
            assert!(called_as_sendmail(program.as_ref()), "{program}");
        }
        assert!(!called_as_sendmail("/opt/homebrew/bin/mailroom".as_ref()));
    }
}
