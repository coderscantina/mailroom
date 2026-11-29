#!/usr/bin/env bash
# The release gate journeys (milestone 11) against one binary: first start with no flags, a
# Laravel-style app (Symfony Mailer, as Laravel's smtp mailer uses) sending as `shop`, a
# Playwright test waiting for the reset link, an agent reading a code over MCP, chaos,
# release to a second Mailroom as the relay, and export and ingest. Needs bash, curl, php
# 8.2 or newer with composer, and Node for Playwright.
#
#   scripts/gate/journeys.sh target/release/mailroom
#   PLAYWRIGHT="npx playwright" scripts/gate/journeys.sh <binary>   # the default runs apps/web's
#
# Uses ports 1025 and 8025 (the first start takes the defaults), 1701, 1702, 8701 and 8702,
# and a throwaway HOME. Prints one PASS or FAIL line per check and exits 1 on any FAIL.
set -uo pipefail
BIN=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
PLAYWRIGHT=${PLAYWRIGHT:-$REPO/apps/web/node_modules/.bin/playwright}
# The journey spec resolves @playwright/test from apps/web unless pw/ has its own install.
[ -e "$HERE/pw/node_modules" ] || ln -s "$REPO/apps/web/node_modules" "$HERE/pw/node_modules"
[ -d "$HERE/app/vendor" ] || composer install --quiet --no-interaction --working-dir "$HERE/app"
work=$(mktemp -d)
pids=()
failed=0
cleanup() {
  for pid in "${pids[@]}"; do kill -TERM "$pid" 2> /dev/null; wait "$pid" 2> /dev/null; done
  rm -rf "$work"
}
trap cleanup EXIT

pass() { echo "PASS  $1"; }
fail() { echo "FAIL  $1"; failed=$((failed + 1)); }
check() { if eval "$2"; then pass "$1"; else fail "$1"; fi; }
up() { for _ in $(seq 100); do curl -fsS "$1/healthz" > /dev/null 2>&1 && return 0; sleep 0.1; done; return 1; }
json() { php -r '$d = json_decode(stream_get_contents(STDIN), true); foreach (explode(".", $argv[1]) as $k) { $d = $d[$k] ?? null; } echo is_bool($d) ? var_export($d, true) : (is_scalar($d) ? $d : json_encode($d));' "$1"; }

echo "binary: $("$BIN" --version), $(uname -sm)"

# 1. First start with no flags, in a fresh home. Every Mailroom call gets that home, so no
# config.toml of the machine is read; PHP and Node keep the real one.
home=$work/home
mkdir -p "$home"
mr() { HOME=$home "$BIN" "$@"; }
(cd "$work" && HOME=$home exec "$BIN" serve) > "$work/default.log" 2>&1 &
pids+=($!)
API=http://127.0.0.1:8025
check "first start: answers on $API" "up $API"
check "first start: SMTP on 127.0.0.1:1025 greets" "php -r '\$s = fsockopen(\"127.0.0.1\", 1025); echo fgets(\$s);' | grep -q '^220 '"
info=$(curl -fsS $API/api/info)
data_dir=$(echo "$info" | json data_dir)
echo "      data dir $data_dir, smtp $(echo "$info" | json smtp.addr), http $(echo "$info" | json http.addr), token required $(echo "$info" | json token_required)"
check "first start: binds loopback only" "[ \"$(echo "$info" | json smtp.addr)\" = 127.0.0.1:1025 ] && [ \"$(echo "$info" | json http.addr)\" = 127.0.0.1:8025 ]"
check "first start: data dir under the fresh home, mode 700" "case '$data_dir' in '$home'/*) true;; *) false;; esac && [ \"\$(stat -c %a '$data_dir' 2> /dev/null || stat -f %Lp '$data_dir')\" = 700 ]"
check "first start: the UI is served from the binary" "curl -fsS $API/ | grep -q '<div id=\"app\"'"

# 2. A Laravel-style app sends with SMTP user shop.
url=$(php "$HERE/app/send.php" shop reset ada@example.com)
check "app: Symfony Mailer as shop sends a reset mail" "[ -n '$url' ]"
curl -fsS "$API/api/messages/latest?inbox=shop" > "$work/latest.json"
check "app: it lands in shop with its username and the reset link" "[ \"\$(json inbox < '$work/latest.json')\" = shop ] && [ \"\$(json smtp_username < '$work/latest.json')\" = shop ] && [ \"\$(json links.0.url < '$work/latest.json')\" = '$url' ] && [ \"\$(json links.0.kind < '$work/latest.json')\" = reset ]"

# 3. A Playwright test waits for the reset link through the API.
if (cd "$HERE/pw" && MAILROOM_URL=$API $PLAYWRIGHT test --config playwright.config.ts > "$work/pw.log" 2>&1); then
  pass "playwright: the reset link arrives through /api/wait"
else
  fail "playwright: the reset link arrives through /api/wait"; cat "$work/pw.log"
fi
code=$(mr wait --inbox shop --query to:ada@example.com --since 2m --extract link)
check "cli: mailroom wait --extract link prints the link" "[ -n '$url' ] && [ '$code' = '$url' ]"

# 4. An agent reads an OTP over MCP, through the stdio bridge and over HTTP.
if HOME=$home php "$HERE/app/agent.php" "$BIN" $API auth > "$work/agent.log" 2>&1; then pass "mcp: an agent reads the sign-in code through mailroom mcp"; else fail "mcp: an agent reads the sign-in code through mailroom mcp"; fi
sed 's/^/      /' "$work/agent.log"
otp=$(curl -fsS -X POST $API/mcp -H 'content-type: application/json' -H 'accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_code","arguments":{"id":"latest","inbox":"auth"}}}' | json result.structuredContent.code)
check "mcp: get_code over streamable HTTP reads the same code" "[ -n '$otp' ] && grep -q 'app sent $otp,' '$work/agent.log'"

# 5. Chaos fails one inbox's sends and leaves the others alone.
curl -fsS -X PATCH $API/api/inboxes/flaky -H 'content-type: application/json' -d '{"chaos":{"rcpt_to":{"code":451,"probability":100}}}' > /dev/null
php "$HERE/app/send.php" flaky code bob@example.com > /dev/null 2> "$work/chaos.err"
check "chaos: the app's send as flaky fails with 451" "grep -q 451 '$work/chaos.err'"
check "chaos: a send as calm still lands" "php '$HERE/app/send.php' calm code bob@example.com > /dev/null"
curl -fsS -X PATCH $API/api/inboxes/flaky -H 'content-type: application/json' -d '{"chaos":{}}' > /dev/null
check "chaos: off again, the next send as flaky lands" "php '$HERE/app/send.php' flaky code bob@example.com > /dev/null && [ \"\$(curl -fsS $API/api/inboxes/flaky | json total)\" = 1 ]"

# 6. Release to a local relay: a second Mailroom is the relay.
cat > "$work/relay.toml" << EOF
[relay]
host = "127.0.0.1"
port = 1702
tls = "none"
allowed_recipients = ["*@example.test"]
subject_prefix = "[staging]"
EOF
HOME=$home "$BIN" serve --data-dir "$work/a" --smtp-bind 127.0.0.1:1701 --http-bind 127.0.0.1:8701 --config "$work/relay.toml" > "$work/a.log" 2>&1 &
pids+=($!)
HOME=$home "$BIN" serve --data-dir "$work/b" --smtp-bind 127.0.0.1:1702 --http-bind 127.0.0.1:8702 > "$work/b.log" 2>&1 &
pids+=($!)
up http://127.0.0.1:8701 && up http://127.0.0.1:8702
MAIL_PORT=1701 php "$HERE/app/send.php" shop reset lin@example.test > /dev/null
released=$(curl -fsS -X POST "http://127.0.0.1:8701/api/messages/latest/release?inbox=shop" -H 'content-type: application/json' -d '{}')
check "release: the relay accepts it" "[ \"$(echo "$released" | json ok)\" = true ]"
curl -fsS -o "$work/tools.json" -X POST http://127.0.0.1:8701/mcp -H 'content-type: application/json' -H 'accept: application/json, text/event-stream' -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
check "release: with a relay, MCP lists release_message" "grep -q '\"name\":\"release_message\"' '$work/tools.json'"
sleep 0.3
curl -fsS "http://127.0.0.1:8701/api/messages/latest/raw?inbox=shop" | sed 's/^Subject: /Subject: [staging] /' > "$work/sent.eml"
curl -fsS "http://127.0.0.1:8702/api/messages/latest/raw" > "$work/relayed.eml"
check "release: the relay stored the bytes, only the subject prefixed" "[ -s '$work/relayed.eml' ] && grep -q '^Subject: \[staging\] ' '$work/relayed.eml' && cmp -s '$work/sent.eml' '$work/relayed.eml'"
status=$(curl -s -o "$work/blocked.json" -w '%{http_code}' -X POST "http://127.0.0.1:8701/api/messages/latest/release?inbox=shop" -H 'content-type: application/json' -d '{"to":["boss@elsewhere.test"]}')
check "release: a recipient outside the allowlist is refused with 422" "[ $status = 422 ] && grep -q release_blocked '$work/blocked.json' && [ \"\$(curl -fsS http://127.0.0.1:8702/api/info | json message_count)\" = 1 ]"

# 7. Ingest and export: shop out as mbox, into another inbox, out again, compared byte for byte.
mr export --inbox shop --dir "$work/shop-eml" > /dev/null
mr export --inbox shop --mbox "$work/shop.mbox" > /dev/null
mr ingest --inbox shop-copy "$work/shop.mbox" > /dev/null
mr export --inbox shop-copy --dir "$work/copy-eml" > /dev/null
same=1
originals=("$work"/shop-eml/*.eml)
copies=("$work"/copy-eml/*.eml)
[ ${#originals[@]} -eq ${#copies[@]} ] || same=0
for i in "${!originals[@]}"; do cmp -s "${originals[$i]}" "${copies[$i]}" || same=0; done
check "export and ingest: ${#originals[@]} messages through mbox keep their bytes" "[ $same = 1 ] && [ ${#originals[@]} -ge 2 ]"
kill -TERM "${pids[0]}"; wait "${pids[0]}"; code=$?
check "first start: SIGTERM stops it with exit 0" "[ $code = 0 ]"
mr export --inbox shop-copy --data-dir "$data_dir" --dir "$work/offline-eml" > /dev/null
offline=1
for i in "${!copies[@]}"; do cmp -s "${copies[$i]}" "$work/offline-eml/$(basename "${copies[$i]}")" || offline=0; done
check "export offline from the data dir matches" "[ $offline = 1 ] && [ ${#copies[@]} -ge 2 ]"
check "logs: no ERROR or panic in any server log" "! grep -hE ' ERROR |panicked' '$work/default.log' '$work/a.log' '$work/b.log'"

echo "$failed failed"
exit $((failed > 0))
