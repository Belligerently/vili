#!/usr/bin/env bash
# M7.5: functional comparison of three more odin-http examples (pinned in
# third_party/corpus/odin-http, unmodified): `complete`, `readme` and `routing`. Each is
# built with the official compiler (-o:none) and with Vili. Each build is started from its
# example directory and sent the same requests with curl, then stopped with SIGKILL (as in
# m7/scripts/odin_http_probe.sh, the examples do not always exit on SIGINT). The responses
# (status line, headers and body; see `norm`) of the two builds are compared.
#
# Usage: m7.5/scripts/odin_http_examples.sh OUT_DIR   (from the repository root; needs curl,
# and the ports 6969 and 8080 free on 127.0.0.1)
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${1:?usage: odin_http_examples.sh OUT_DIR}"
ODIN="$ROOT/third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin"
VILI="${VILI:-$ROOT/target/release/vili}"
export ODIN_ROOT="$ROOT/third_party/odin"
EX="$ROOT/third_party/corpus/odin-http/examples"
mkdir -p "$OUT"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

port_of() { case "$1" in routing) echo 8080 ;; *) echo 6969 ;; esac; }
paths_of() {
	case "$1" in
	complete) echo "/ /ping /api /users/alice/comments/42 /cookies /nope" ;;
	readme) echo "/ /ping /api /index /users/bob/comments/7 /cookies /main.odin /nope" ;;
	routing) echo "/ /nope /a/b?c=d" ;;
	esac
}
post_of() { case "$1" in complete) echo /echo ;; *) echo /ping ;; esac; }
data_of() { case "$1" in routing) echo '{"name": "Vili"}' ;; *) echo 'hello=world' ;; esac; }

# A response as compared: CRs removed, the `date` header and cookie expiry times masked
# (wall clock), and the headers sorted. odin-http keeps headers in a map, whose iteration
# order differs from run to run with either compiler (checked: official's own order varies).
norm() {
	python3 -I -c '
import re, sys
t = sys.stdin.read().replace("\r", "")
head, sep, body = t.partition("\n\n")
lines = head.split("\n")
hdrs = sorted(re.sub(r"Expires=[^;]*;", "Expires=X;", re.sub(r"^date: .*", "date: X", l)) for l in lines[1:])
sys.stdout.write("\n".join(lines[:1] + hdrs) + sep + body)
'
}

probe() { # probe EXAMPLE BINARY OUTFILE
	local ex=$1 bin=$2 out=$3 port pid
	port=$(port_of "$ex")
	local log="$WORK/$(basename "$out").log"
	# Wait (up to a minute) until no socket uses the port: `complete` and `readme` share 6969,
	# and a server started while connections of the one stopped before it are still in
	# TIME_WAIT could fail to bind with Address_In_Use. Seen when checking the installed
	# alpha.3 release: its `readme` build, which has the same code as the development
	# compiler's, failed to bind whenever such sockets remained, and passed once they cleared.
	for _ in $(seq 120); do
		[ -z "$(netstat -an -p tcp | awk -v p=".$port" 'substr($4, length($4) - length(p) + 1) == p')" ] && break
		sleep 0.5
	done
	(cd "$EX/$ex" && exec "$bin") > "$log" 2>&1 &
	pid=$!
	for _ in $(seq 40); do curl -s -o /dev/null --max-time 1 "http://127.0.0.1:$port/" && break; sleep 0.25; done
	{
		for p in $(paths_of "$ex"); do
			echo "== GET $p"
			curl -s -i --max-time 3 "http://127.0.0.1:$port$p" | norm
			echo
		done
		echo "== POST $(post_of "$ex")"
		curl -s -i --max-time 3 -X POST -d "$(data_of "$ex")" "http://127.0.0.1:$port$(post_of "$ex")" | norm
		echo
		echo "== 20 concurrent GET /"
		seq 20 | xargs -P 10 -I{} curl -s -o /dev/null -w "%{http_code}\n" --max-time 5 "http://127.0.0.1:$port/" | sort | uniq -c
		if [ "$ex" = routing ]; then
			# Last: the example's `/hello/(%w+)` handler responds twice, so with either
			# compiler it asserts ("response has already been sent") after answering, which
			# ends the server.
			echo "== GET /hello/world"
			curl -s -i --max-time 3 "http://127.0.0.1:$port/hello/world" | norm
			echo
			sleep 0.5
		fi
	} > "$out"
	kill -9 "$pid" 2>/dev/null
	wait "$pid" 2>/dev/null
	# The server log has local paths and times: only an assertion line is kept, its path cut
	# to the example's.
	grep -h "runtime assertion" "$log" | sed "s|^.*/examples/|examples/|" >> "$out"
}

status=0
for ex in complete readme routing; do
	"$ODIN" build "$EX/$ex" -o:none -out:"$WORK/$ex.official" > "$WORK/$ex.official.err" 2>&1 || { echo "$ex: official build failed"; status=1; continue; }
	"$VILI" build "$EX/$ex" -out:"$WORK/$ex.vili" > "$WORK/$ex.vili.err" 2>&1 || { echo "$ex: vili build failed"; head -3 "$WORK/$ex.vili.err"; status=1; continue; }
	probe "$ex" "$WORK/$ex.official" "$OUT/$ex.official.txt"
	probe "$ex" "$WORK/$ex.vili" "$OUT/$ex.vili.txt"
	if cmp -s "$OUT/$ex.official.txt" "$OUT/$ex.vili.txt"; then
		echo "$ex: identical ($(grep -c '^== ' "$OUT/$ex.vili.txt") request groups)"
	else
		echo "$ex: DIFFERENT"
		diff "$OUT/$ex.official.txt" "$OUT/$ex.vili.txt" | head -30
		status=1
	fi
done
exit $status
