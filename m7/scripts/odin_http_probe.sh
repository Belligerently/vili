#!/bin/bash
# M7 functional check of odin-http examples/minimal: usage odin_http_probe.sh BINARY LABEL.
# Starts the server (127.0.0.1:8080), sends plain, POST, keep-alive and 50 concurrent
# requests with curl, then SIGINT. Writes LABEL.out (responses) and LABEL.log (server log).
# Note: after the concurrent burst neither official's nor Vili's build exits on SIGINT
# (see m7/results/projects/odin-http.md); stop it with kill -9 if it hangs.
bin=$1; label=$2
"$bin" > "$label.log" 2>&1 &
pid=$!
sleep 1.5
{
  for i in 1 2 3; do curl -s -o /dev/null -w "%{http_code} %{size_download}\n" --max-time 3 http://127.0.0.1:8080/; done
  curl -s -i --max-time 3 -X POST -d 'hello=world' http://127.0.0.1:8080/x | tr -d '\r' | sed 's/^date: .*/date: X/'
  curl -s -o /dev/null -w "keepalive %{http_code} %{num_connects}\n" --max-time 3 http://127.0.0.1:8080/a http://127.0.0.1:8080/b
  # 50 concurrent requests
  seq 50 | xargs -P 25 -I{} curl -s -o /dev/null -w "%{http_code}\n" --max-time 5 http://127.0.0.1:8080/{} | sort | uniq -c
} > "$label.out"
kill -INT $pid; wait $pid; echo "exit $?" >> "$label.out"
tail -1 "$label.log" >> "$label.out"
