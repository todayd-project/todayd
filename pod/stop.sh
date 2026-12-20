#!/usr/bin/env bash
# Stops the pod. Its volumes (the journal, tokens and history) are kept.
# With --docker, also stops Docker itself if no other containers are
# running. Run from anywhere: ./pod/stop.sh [--docker]
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
stop_docker=false
for arg in "$@"; do
  case "$arg" in
    --docker) stop_docker=true ;;
    *) echo "Usage: $0 [--docker]" >&2; exit 2 ;;
  esac
done

if ! systemctl is-active --quiet docker; then
  echo "Docker isn't running; the pod is already stopped."
  exit 0
fi

docker=(docker)
if ! docker info >/dev/null 2>&1; then
  docker=(sudo docker)
fi

echo "Stopping the pod…"
# `down` without `-v`: the volumes stay.
"${docker[@]}" compose -f "$repo/pod/compose.yaml" down

if $stop_docker; then
  if [ -n "$("${docker[@]}" ps -q)" ]; then
    echo "Other containers are running; leaving Docker on."
  else
    echo "Stopping Docker…"
    # The socket would start Docker again on the next docker command.
    sudo systemctl stop docker.socket docker
  fi
fi
