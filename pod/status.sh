#!/usr/bin/env bash
# Shows whether the pod is up: Docker, the container and its health check,
# the answer from /health, the devices, and the last lines of its log.
# Run from anywhere: ./pod/status.sh [lines of log, default 15]
set -uo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
log_lines="${1:-15}"

if ! systemctl is-active --quiet docker; then
  echo "Docker: stopped (start the pod with ./pod/start.sh)"
  exit 1
fi
echo "Docker: running"

docker=(docker)
if ! docker info >/dev/null 2>&1; then
  docker=(sudo docker)
fi
compose=("${docker[@]}" compose -f "$repo/pod/compose.yaml")

state="$("${compose[@]}" ps -a --format '{{.State}} ({{.Status}})' pod 2>/dev/null)"
if [ -z "$state" ]; then
  if "${docker[@]}" image inspect todayd-pod >/dev/null 2>&1; then
    echo "Pod: image built, not started (start it with ./pod/start.sh)"
  else
    echo "Pod: image not built yet; the last build failed or was stopped (./pod/start.sh builds it)"
  fi
  exit 1
fi
echo "Pod: $state"

if curl -fsS --max-time 3 http://127.0.0.1:7531/health >/dev/null 2>&1; then
  echo "Health: ok at http://127.0.0.1:7531"
else
  echo "Health: not answering at http://127.0.0.1:7531"
fi

if [[ "$state" == running* ]]; then
  echo
  echo "Devices:"
  "${compose[@]}" exec -T pod todayd-pod token list | sed 's/^/  /'
fi

echo
echo "Log (last $log_lines lines):"
"${compose[@]}" logs --no-log-prefix --tail "$log_lines" pod | sed 's/^/  /'
