use std::process::ExitCode;

use mailroom_server::cli;
use mailroom_server::config::{Cli, Command};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_env("MAILROOM_LOG").unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        // A closed stderr (a detached shell, a closed pipe) must not take the server down.
        .log_internal_errors(false)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .init();

    // Installed or linked as `sendmail`, the binary is sendmail.
    let called_as_sendmail = std::env::args_os()
        .next()
        .and_then(|program| {
            std::path::Path::new(&program)
                .file_stem()
                .map(|stem| stem == "sendmail")
        })
        .unwrap_or(false);
    if called_as_sendmail {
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
