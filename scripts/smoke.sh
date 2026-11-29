#!/usr/bin/env bash
# Smoke-tests a built binary: starts it on a throwaway data dir, sends one message over SMTP
# with curl, waits for it over HTTP and stops the server. The release workflow runs it on
# every target before packaging; it runs the same way on macOS, Linux and Git Bash on Windows.
#
#   scripts/smoke.sh target/release/mailroom                          # SMTP 1625, HTTP 8625
#   SMOKE_SMTP_PORT=1626 SMOKE_HTTP_PORT=8626 scripts/smoke.sh <binary>  # other ports
#   scripts/smoke.sh arch -x86_64 <binary>                            # under Rosetta
set -euo pipefail

if [ $# -eq 0 ]; then
  echo "usage: scripts/smoke.sh <binary, or a command that runs it>" >&2
  exit 2
fi
smtp_port=${SMOKE_SMTP_PORT:-1625}
http_port=${SMOKE_HTTP_PORT:-8625}
api="http://127.0.0.1:$http_port"

work=$(mktemp -d)
pid=""
cleanup() {
  if [ -n "$pid" ]; then
    kill "$pid" 2> /dev/null || true
    wait "$pid" 2> /dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

fail() {
  echo "smoke test failed: $1" >&2
  echo "--- server log" >&2
  cat "$work/server.log" >&2 || true
  exit 1
}

"$@" --version
"$@" serve --data-dir "$work/data" \
  --smtp-bind "127.0.0.1:$smtp_port" --http-bind "127.0.0.1:$http_port" > "$work/server.log" 2>&1 &
pid=$!

for _ in $(seq 100); do
  curl -fsS "$api/healthz" > /dev/null 2>&1 && break
  kill -0 "$pid" 2> /dev/null || fail "the server exited during startup"
  sleep 0.1
done
curl -fsS "$api/healthz" > /dev/null || fail "no answer on $api/healthz after 10 seconds"

printf '%s\r\n' \
  'From: Smoke <smoke@example.com>' \
  'To: Dev <dev@example.com>' \
  'Subject: Smoke test' \
  'X-Inbox: smoke' \
  '' \
  'Your code is 424242.' > "$work/message.eml"
curl -fsS "smtp://127.0.0.1:$smtp_port" --mail-from smoke@example.com --mail-rcpt dev@example.com \
  --upload-file "$work/message.eml" || fail "SMTP delivery failed"

answer=$(curl -fsS "$api/api/wait?inbox=smoke&since=1m&extract=code&timeout=10s") ||
  fail "the message did not arrive"
case "$answer" in
  *'"code":"424242"'*) echo "smoke test passed: one message stored and its code read" ;;
  *) fail "unexpected answer: $answer" ;;
esac
