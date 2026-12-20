#!/usr/bin/env bash
# Starts Docker if it isn't running, builds and starts the pod, and waits
# until it answers. If the pod has no devices yet, makes a token for this
# computer and prints it. With --app, then runs the desktop app
# (`pnpm tauri dev`) too. Run from anywhere: ./pod/start.sh [--app]
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
compose_file="$repo/pod/compose.yaml"
run_app=false
for arg in "$@"; do
  case "$arg" in
    --app) run_app=true ;;
    *) echo "Usage: $0 [--app]" >&2; exit 2 ;;
  esac
done

if ! systemctl is-active --quiet docker; then
  echo "Starting Docker…"
  sudo systemctl start docker
fi

# Without membership in the docker group, docker needs sudo.
docker=(docker)
if ! docker info >/dev/null 2>&1; then
  docker=(sudo docker)
fi
compose=("${docker[@]}" compose -f "$compose_file")

# The pod's "today" follows TZ; default to this computer's time zone.
export TZ="${TZ:-$(timedatectl show -p Timezone --value 2>/dev/null || echo UTC)}"

# Built here rather than by `compose up --build`: on the host's network,
# since Docker's own network stalls downloads behind a VPN, and Compose's
# builder (Bake) refuses the host network without an extra permission.
echo "Building the pod's image…"
# With the demo plugin, which the test journal's template uses.
"${docker[@]}" build --network host --build-arg FEATURES=demo -f "$repo/pod/Dockerfile" -t todayd-pod "$repo"

# The model for search by meaning: built once, then from the cache.
echo "Building the model's image…"
"${docker[@]}" build --network host -t todayd-embed "$repo/pod/embed"

echo "Starting the pod (TZ=$TZ)…"
"${compose[@]}" up -d

echo -n "Waiting for the pod"
for _ in $(seq 1 30); do
  if "${compose[@]}" exec -T pod todayd-pod health >/dev/null 2>&1; then
    echo " – up at http://127.0.0.1:7531"
    break
  fi
  echo -n .
  sleep 1
done
if ! "${compose[@]}" exec -T pod todayd-pod health >/dev/null 2>&1; then
  echo
  echo "The pod didn't answer. Its log:" >&2
  "${compose[@]}" logs --tail 30 pod >&2
  exit 1
fi

if "${compose[@]}" exec -T pod todayd-pod token list | grep -q '^No devices'; then
  "${compose[@]}" exec -T pod todayd-pod token add "$(hostname)"
else
  echo "Devices:"
  "${compose[@]}" exec -T pod todayd-pod token list
fi

if $run_app; then
  cd "$repo"
  exec mise exec -- pnpm tauri dev
fi
