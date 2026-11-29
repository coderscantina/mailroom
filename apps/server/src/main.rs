use std::process::ExitCode;

use mailroom_server::cli;
use mailroom_server::config::{Cli, Command};
use tracing_subscriber::EnvFilter;

#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[tokio::main]
async fn main() -> ExitCode {
    #[cfg(target_env = "musl")]
    tune_allocator();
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

/// mimalloc 3 keeps freed memory for a second before it returns it, and commits its first arena
/// up front. Together that put idle RSS at 23 MiB and 20 senders' RSS at 150 MiB or more, so
/// purge freed memory at once and commit on demand. The options are not in the `mimalloc`
/// crate's API, so this declares `mi_option_set` and uses the option numbers of
/// `mi_option_e` in the pinned version.
#[cfg(target_env = "musl")]
fn tune_allocator() {
    unsafe extern "C" {
        fn mi_option_set(option: i32, value: std::ffi::c_long);
    }
    // Indexes into `mi_option_e` in libmimalloc-sys 0.1.49, c_src/mimalloc/v3/include/mimalloc.h.
    // The crate exports no constant for them; recheck both when bumping the pinned mimalloc.
    const ARENA_EAGER_COMMIT: i32 = 4;
    const PURGE_DELAY: i32 = 15;
    // SAFETY: `mi_option_set` only stores the value, and nothing else touches the options.
    unsafe {
        mi_option_set(ARENA_EAGER_COMMIT, 0);
        mi_option_set(PURGE_DELAY, 0);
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
