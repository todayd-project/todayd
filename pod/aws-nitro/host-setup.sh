#!/usr/bin/env bash
# Prepares an EC2 host (arm64, Graviton) to run pods as AWS Nitro Sandboxes
# (docs/areas/private-pod.md; docs/epics/private-pod-platform.md, PP-A1's
# guide for what comes before this): a pinned Firecracker, the
# `todayd-nitro` user it runs as, the folders, `nitro-pod`, the systemd
# units, the guests' network rules, the router of the sandboxes' TLS
# connections and the sessions' service. Safe to run again: it changes only
# what differs. Behind a front: TODAYD_FRONT=<the front's private address>
# (below, "A host behind a front").
# Run as root from the repo (or a copy of pod/aws-nitro/): sudo pod/aws-nitro/host-setup.sh
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"

# Pinned, with the hash checked on download.
FIRECRACKER_VERSION=v1.18.0
FIRECRACKER_SHA256=2a6130ff0338901ff9d7fbd73ce046c6b1c6123889dc84a34d678aa53bd0c0c2

state=/var/lib/todayd-nitro

if [[ $EUID -ne 0 ]]; then
  echo "Run as root: sudo $0" >&2
  exit 1
fi
arch="$(uname -m)"
if [[ "$arch" != aarch64 ]]; then
  echo "Only arm64 (Graviton) hosts with Nitro Sandboxes." >&2
  exit 1
fi
if [[ ! -e /dev/nitro_enclaves ]]; then
  echo "No /dev/nitro_enclaves: launch the instance with sandboxes enabled and reserve their memory (the epic, PP-A1)." >&2
  exit 1
fi
for tool in curl ip nft systemctl sha256sum tar docker; do
  command -v "$tool" >/dev/null || { echo "Missing $tool; install it first." >&2; exit 1; }
done

download() { # url sha256 destination
  local tmp
  tmp="$(mktemp)"
  curl -fsSL -o "$tmp" "$1"
  if ! echo "$2  $tmp" | sha256sum -c --quiet -; then
    rm -f "$tmp"
    echo "The download of $1 doesn't match its pinned hash." >&2
    exit 1
  fi
  mv "$tmp" "$3"
}

# The user Firecracker and the router run as.
if ! id todayd-nitro >/dev/null 2>&1; then
  echo "Adding the todayd-nitro user…"
  useradd --system --no-create-home --home-dir "$state" --shell "$(command -v nologin || echo /usr/sbin/nologin)" todayd-nitro
fi
# The sandboxes' device is root's alone as it comes.
echo 'KERNEL=="nitro_enclaves", GROUP="todayd-nitro", MODE="0660"' >/etc/udev/rules.d/90-todayd-nitro.rules
udevadm control --reload
udevadm trigger /dev/nitro_enclaves

if [[ "$(/usr/local/bin/firecracker --version 2>/dev/null | head -1)" != "Firecracker $FIRECRACKER_VERSION" ]]; then
  echo "Installing Firecracker $FIRECRACKER_VERSION…"
  work="$(mktemp -d)"
  download "https://github.com/firecracker-microvm/firecracker/releases/download/$FIRECRACKER_VERSION/firecracker-$FIRECRACKER_VERSION-$arch.tgz" \
    "$FIRECRACKER_SHA256" "$work/firecracker.tgz"
  tar -xzf "$work/firecracker.tgz" -C "$work"
  install -m 0755 "$work/release-$FIRECRACKER_VERSION-$arch/firecracker-$FIRECRACKER_VERSION-$arch" /usr/local/bin/firecracker
  rm -rf "$work"
fi

install -d -m 0755 "$state" "$state/images" "$state/pods"
install -m 0755 "$here/nitro-pod" /usr/local/bin/nitro-pod
install -d -m 0755 /etc/todayd-nitro
install -m 0644 "$here/rules.nft" /etc/todayd-nitro/rules.nft
install -m 0644 "$here/todayd-nitro@.service" "$here/todayd-nitro-net.service" \
  "$here/todayd-nitro-route.service" "$here/todayd-nitro-session.service" /etc/systemd/system/
# Forwarding for the guests' traffic, also after a reboot.
echo "net.ipv4.ip_forward = 1" >/etc/sysctl.d/90-todayd-nitro.conf

# The router of the sandboxes' TLS connections, and the sessions' service.
# Built in Docker, as the images are (the host has no Rust), and linked
# with musl so that they run outside the container; from the copy of the
# repo this script is in.
repo="$(cd "$here/../.." && pwd)"
for program in route session; do
  sources="$(cat "$here/$program"/Cargo.toml "$here/$program"/src/*.rs | sha256sum | cut -c1-16)"
  if [[ "$(cat "$state/$program.built" 2>/dev/null)" != "$sources" || ! -x "/usr/local/bin/todayd-$program" ]]; then
    echo "Building todayd-$program…"
    docker run --rm -v "$repo":/src:ro -v todayd-route-target:/target -v todayd-route-cargo:/usr/local/cargo/registry \
      -w /src rust:1-trixie sh -c "rustup -q target add aarch64-unknown-linux-musl >/dev/null 2>&1 &&
        cargo build -q --release --locked -p todayd-nitro-$program --target aarch64-unknown-linux-musl --target-dir /target &&
        cat /target/aarch64-unknown-linux-musl/release/todayd-$program" >"$state/todayd-$program.new"
    install -m 0755 "$state/todayd-$program.new" "/usr/local/bin/todayd-$program"
    rm -f "$state/todayd-$program.new"
    echo "$sources" >"$state/$program.built"
  fi
done
# Which bucket the sessions' pods keep their journals in: this host's to
# say, and kept when it is set already.
if [[ ! -f /etc/todayd-nitro/session.env ]]; then
  region="$(curl -sf -m 2 -H "X-aws-ec2-metadata-token: $(curl -sf -m 2 -X PUT -H 'X-aws-ec2-metadata-token-ttl-seconds: 60' http://169.254.169.254/latest/api/token)" http://169.254.169.254/latest/meta-data/placement/region || true)"
  printf 'TODAYD_STORE_BUCKET=%s\nTODAYD_STORE_REGION=%s\n' "${TODAYD_STORE_BUCKET:-}" "${TODAYD_STORE_REGION:-$region}" >/etc/todayd-nitro/session.env
  [[ -n "${TODAYD_STORE_BUCKET:-}" ]] || echo "Set the bucket in /etc/todayd-nitro/session.env, then: systemctl restart todayd-nitro-session" >&2
fi

# A host behind a front (docs/epics/beta-path.md, PATH-6; beta-public-door.md,
# DOOR-1). With TODAYD_FRONT set to the front's private address, the router
# takes the front's connections only, and the sessions' service listens on
# this host's private address (TODAYD_PRIVATE, or the instance's own) and
# answers the control plane there only, giving no credentials: the control
# plane gives them, for an account's prefix. TODAYD_IMAGE, if set, is the
# image an account's new pod is made with at its first session (without
# it, only pods made by hand are served); TODAYD_SLOTS, if set, is the most
# that run at once: without it, as many as the host's pool holds
# (todayd-session works it out, so a larger pool is more of them with
# nothing set here). Written to files of their own, each rewritten whole on
# a run.
# Without TODAYD_FRONT nothing here is written: the tailnet, as before.
if [[ -n "${TODAYD_FRONT:-}" ]]; then
  private="${TODAYD_PRIVATE:-$(curl -sf -m 2 -H "X-aws-ec2-metadata-token: $(curl -sf -m 2 -X PUT -H 'X-aws-ec2-metadata-token-ttl-seconds: 60' http://169.254.169.254/latest/api/token)" http://169.254.169.254/latest/meta-data/local-ipv4 || true)}"
  if [[ -z "$private" ]]; then
    echo "No private address found: set TODAYD_PRIVATE." >&2
    exit 1
  fi
  printf 'TODAYD_ROUTE_FRONT=%s\n' "$TODAYD_FRONT" >/etc/todayd-nitro/route.env
  {
    printf 'TODAYD_SESSION_LISTEN=%s:7540\n' "$private"
    printf 'TODAYD_SESSION_CONTROL=%s\n' "$TODAYD_FRONT"
    if [[ -n "${TODAYD_SLOTS:-}" ]]; then
      printf 'TODAYD_SESSION_SLOTS=%s\n' "$TODAYD_SLOTS"
    fi
    if [[ -n "${TODAYD_IMAGE:-}" ]]; then
      printf 'TODAYD_SESSION_IMAGE=%s\n' "$TODAYD_IMAGE"
    fi
  } >/etc/todayd-nitro/session-front.env
  echo "Behind the front $TODAYD_FRONT. On the front: todayd-control host-add <name> $private:443 $private:7540"
fi

systemctl daemon-reload
systemctl enable todayd-nitro-net.service todayd-nitro-route.service todayd-nitro-session.service >/dev/null 2>&1
# Restarted, so changed rules and programs take effect.
systemctl restart todayd-nitro-net.service todayd-nitro-route.service todayd-nitro-session.service

echo "Ready: Firecracker $FIRECRACKER_VERSION, for Nitro Sandboxes. Next: sudo nitro-pod create <pod> <folder from pod/aws-nitro/build-image.sh>"
