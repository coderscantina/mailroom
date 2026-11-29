#!/usr/bin/env bash
# Prints the Homebrew formula for a release, from the .sha256 files scripts/package.sh wrote.
# The release workflow commits it to coderscantina/homebrew-tap as Formula/mailroom.rb.
#
#   scripts/homebrew-formula.sh 26.11.29-abc1234 dist > mailroom.rb
#   scripts/homebrew-formula.sh 26.11.29-abc1234 dist "file://$PWD/dist" > mailroom.rb   # local archives
set -euo pipefail

if [ $# -lt 2 ] || [ $# -gt 3 ]; then
  echo "usage: scripts/homebrew-formula.sh <release> <dist dir> [archive base url]" >&2
  exit 2
fi
release=$1
dist=$2
base=${3:-'https://github.com/coderscantina/mailroom/releases/download/v#{version}'}

# The checksum of one target's archive.
sha() {
  local file="$dist/mailroom-$release-$1.tar.gz.sha256"
  if [ ! -f "$file" ]; then
    echo "missing $file" >&2
    exit 1
  fi
  cut -d' ' -f1 < "$file"
}

mac_arm=$(sha aarch64-apple-darwin)
mac_intel=$(sha x86_64-apple-darwin)
linux_arm=$(sha aarch64-unknown-linux-musl)
linux_intel=$(sha x86_64-unknown-linux-musl)
archive="$base/mailroom-#{version}"

cat << EOF
class Mailroom < Formula
  desc "Local mail testing server for developers and coding agents"
  homepage "https://github.com/coderscantina/mailroom"
  version "$release"
  license "MIT"

  on_macos do
    on_arm do
      url "$archive-aarch64-apple-darwin.tar.gz"
      sha256 "$mac_arm"
    end
    on_intel do
      url "$archive-x86_64-apple-darwin.tar.gz"
      sha256 "$mac_intel"
    end
  end

  on_linux do
    on_arm do
      url "$archive-aarch64-unknown-linux-musl.tar.gz"
      sha256 "$linux_arm"
    end
    on_intel do
      url "$archive-x86_64-unknown-linux-musl.tar.gz"
      sha256 "$linux_intel"
    end
  end

  def install
    bin.install "mailroom"
    # Sendmail mode answers to this name too, for sendmail_path and similar settings.
    bin.install_symlink "mailroom" => "mailroom-sendmail"
  end

  service do
    run [opt_bin/"mailroom", "serve"]
    keep_alive true
    log_path var/"log/mailroom.log"
    error_log_path var/"log/mailroom.log"
  end

  def caveats
    <<~TEXT
      SMTP listens on 127.0.0.1:1025 and the UI on http://127.0.0.1:8025, the ports
      Mailpit uses. Stop Mailpit first, or set other ports in ~/.config/mailroom/config.toml.

      Point PHP's sendmail_path, or any other sendmail setting, at:
        #{opt_bin}/mailroom-sendmail
    TEXT
  end

  test do
    assert_match version.to_s.split("-").first, shell_output("#{bin}/mailroom --version")
  end
end
EOF
