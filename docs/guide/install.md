# Install

Mailroom is one binary with the web UI built in. It needs no Docker and no database server.

> The GitHub repository and the Homebrew tap are not public yet, and there is no release. The Homebrew and download commands below start working with the first release. Until then, build from a local checkout.

## Homebrew (macOS and Linux)

```sh
brew install coderscantina/tap/mailroom
brew services start mailroom   # runs `mailroom serve` in the background and restarts it after a login
```

`brew services stop mailroom` stops it. The service logs to `$(brew --prefix)/var/log/mailroom.log`. The formula also links `mailroom-sendmail`, the name to use for `sendmail_path` ([app setup](app-setup.md#php-mail-and-sendmail)).

## Release archives

Each release has one archive per platform, with a `.sha256` file next to it:

- macOS arm64 and x64, signed and notarized
- Linux x64 and arm64, static, so they run on any distribution
- Windows x64, as a `.zip`

```sh
shasum -a 256 -c mailroom-<version>-<target>.tar.gz.sha256
tar -xzf mailroom-<version>-<target>.tar.gz
sudo mv mailroom-<version>-<target>/mailroom /usr/local/bin/
mailroom --version
```

To get `mailroom-sendmail`, link it: `sudo ln -s /usr/local/bin/mailroom /usr/local/bin/mailroom-sendmail`.

## Build from source

You need Rust (`rust-toolchain.toml` pins the version and rustup installs it) and Bun 1.4 or newer. Build the web app first, because the binary embeds it:

```sh
cd apps/web && bun install && bun run build && cd ../..
cargo build --release -p mailroom-server --bin mailroom
./target/release/mailroom --version
```

Without the web build, the binary starts but shows a page that says how to build the UI.

## First start

```sh
mailroom serve
```

SMTP listens on `127.0.0.1:1025` and the UI on <http://127.0.0.1:8025>. These are the ports Mailpit uses. If one is taken, startup fails with "address in use": stop the other program or pass `--smtp-bind` and `--http-bind`. See [configuration](config.md) for every setting.
