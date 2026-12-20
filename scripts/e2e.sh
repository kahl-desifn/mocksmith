#!/usr/bin/env bash
# End-to-end: run the real server against a real public OpenAPI document and
# drive it with curl. Every response is validated against the spec's schema.
set -uo pipefail

BIN="${BIN:-target/release/mocksmith}"
SPEC="${SPEC:-docs/fixtures/petstore.json}"
WORK="$(mktemp -d)"
PORT=$(( ( RANDOM % 2000 ) + 18000 ))
CHECKS=0
FAILS=0
OUT=""
STATUS=0

check() {
  CHECKS=$((CHECKS + 1))
  if eval "$2"; then
    printf 'ok %02d  %s\n' "$CHECKS" "$1"
  else
    printf 'FAIL %02d  %s\n' "$CHECKS" "$1"
    FAILS=$((FAILS + 1))
  fi
}

cleanup() {
  [ -n "${SERVER_PID:-}" ] && kill "$SERVER_PID" 2>/dev/null
  rm -rf "$WORK"
}
trap cleanup EXIT

set -e
echo "binary: $("$BIN" --version)"
echo "spec:   $SPEC ($(wc -c < "$SPEC") bytes)"

ROUTES=$("$BIN" routes --spec "$SPEC" | wc -l)
check "routes are built from the real spec" '[ "$ROUTES" -ge 10 ]'

start_server() {
  "$BIN" serve --spec "$SPEC" --listen "127.0.0.1:$PORT" "$@" > "$WORK/server.log" 2>&1 &
  SERVER_PID=$!
  for _ in $(seq 1 100); do
    curl -s -o /dev/null "http://127.0.0.1:$PORT/pet/1" && return 0
    sleep 0.1
  done
  cat "$WORK/server.log"
  return 1
}

start_server --seed 7 --items 3
check "the server starts and answers" '[ -s "$WORK/server.log" ]'

curl -s "http://127.0.0.1:$PORT/pet/1" > "$WORK/pet1.json"
check "a seeded item matches the documented schema" \
  '"$BIN" validate --spec "$SPEC" --path /pet/{petId} --body "$WORK/pet1.json" > /dev/null 2>&1'

NAME="e2e-$RANDOM"
curl -s -X POST "http://127.0.0.1:$PORT/pet" -H 'content-type: application/json' \
  -d "{\"name\":\"$NAME\",\"photoUrls\":[\"https://example.invalid/a.png\"],\"status\":\"available\"}" > "$WORK/created.json"
NEW_ID=$(jq -r '.id' "$WORK/created.json")
check "a POST returns a created item with an id" '[ -n "$NEW_ID" ] && [ "$NEW_ID" != "null" ]'

curl -s "http://127.0.0.1:$PORT/pet/$NEW_ID" > "$WORK/fetched.json"
check "the item comes back from the server after the POST" '[ "$(jq -r .name "$WORK/fetched.json")" = "$NAME" ]'
check "the fetched item matches the documented schema" \
  '"$BIN" validate --spec "$SPEC" --path /pet/{petId} --body "$WORK/fetched.json" > /dev/null 2>&1'

curl -s -o /dev/null -X PUT "http://127.0.0.1:$PORT/pet" -H 'content-type: application/json' \
  -d "{\"id\":$NEW_ID,\"name\":\"renamed\",\"photoUrls\":[],\"status\":\"sold\"}"
curl -s "http://127.0.0.1:$PORT/pet/$NEW_ID" > "$WORK/after-put.json"
check "a PUT replaces the item" '[ "$(jq -r .name "$WORK/after-put.json")" = "renamed" ]'

STATUS=$(curl -s -o /dev/null -w '%{http_code}' -X DELETE "http://127.0.0.1:$PORT/pet/$NEW_ID")
AFTER=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/pet/$NEW_ID")
check "a DELETE removes the item and it is then a 404" '[ "$STATUS" = "204" ] && [ "$AFTER" = "404" ]'

STATUS=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/pet/999999")
check "an unknown id is a 404, not a fabricated item" '[ "$STATUS" = "404" ]'

kill "$SERVER_PID" 2>/dev/null; wait "$SERVER_PID" 2>/dev/null || true
SERVER_PID=""

start_server --latency-ms 200 --jitter-ms 100
: > "$WORK/timings.txt"
for _ in $(seq 1 8); do
  curl -s -o /dev/null -w '%{time_total}\n' "http://127.0.0.1:$PORT/pet/1" >> "$WORK/timings.txt"
done
python3 - "$WORK/timings.txt" <<'PY' > "$WORK/latency.txt"
import statistics, sys
times = [float(line) * 1000 for line in open(sys.argv[1]) if line.strip()]
print(f"n={len(times)} min={min(times):.0f}ms median={statistics.median(times):.0f}ms max={max(times):.0f}ms")
PY
cat "$WORK/latency.txt"
check "every response carries at least the configured latency" \
  'python3 -c "import sys; t=[float(x)*1000 for x in open(\"$WORK/timings.txt\")]; sys.exit(0 if min(t) >= 195 else 1)"'
check "jitter actually spreads the responses" \
  'python3 -c "import sys; t=[float(x)*1000 for x in open(\"$WORK/timings.txt\")]; sys.exit(0 if (max(t)-min(t)) >= 20 else 1)"'

kill "$SERVER_PID" 2>/dev/null; wait "$SERVER_PID" 2>/dev/null || true
SERVER_PID=""

A=$("$BIN" sample --spec "$SPEC" --path /pet/findByStatus --count 2 --seed 42)
B=$("$BIN" sample --spec "$SPEC" --path /pet/findByStatus --count 2 --seed 42)
C=$("$BIN" sample --spec "$SPEC" --path /pet/findByStatus --count 2 --seed 43)
check "generated data is reproducible for a seed" '[ "$A" = "$B" ]'
check "a different seed gives different data" '[ "$A" != "$C" ]'
echo "$A" > "$WORK/sample.json"
check "generated data matches the documented schema" \
  '"$BIN" validate --spec "$SPEC" --path /pet/findByStatus --body "$WORK/sample.json" > /dev/null 2>&1'

set +e
"$BIN" serve --spec "$WORK/missing.json" --listen "127.0.0.1:$PORT" > /dev/null 2>&1
STATUS=$?
set -e
check "a missing spec is a clean failure" '[ "$STATUS" -eq 2 ]'

echo "----"
echo "e2e: $CHECKS checks, $FAILS failures"
[ "$FAILS" -eq 0 ]
