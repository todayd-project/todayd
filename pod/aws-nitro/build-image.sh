#!/usr/bin/env bash
# Builds a Nitro Sandbox guest's image from this checkout
# (docs/areas/private-pod.md, "The image, the same from any machine";
# docs/epics/beta-trust-chain.md, TRUST-1), in a folder named by what is
# measured:
#
#   <out>/<hash>/vmlinuz      the guest's kernel (Amazon Linux 2023, kernel6.18)
#   <out>/<hash>/initrd.img   todayd-init and the drivers it loads, a few MB
#   <out>/<hash>/disk.img     the image's files (the pod, Python, the
#                             embedding service and its model) as a
#                             read-only ext4, then its dm-verity hash tree
#   <out>/<hash>/cmdline      the kernel's command line for todayd-init,
#                             with the disk's root hash
#
# Only the kernel, the initrd and the command line are measured (PCR0, with
# the launch's settings). The disk is covered through its root hash: the
# guest's kernel refuses a block that doesn't match it. <hash> is the first
# 12 digits of the sha256 of those three files' sha256 lines.
#
#   build-image.sh [--no-cache] [--out <folder>]     (<out>: ~/sandbox)
#
# **The same checkout gives the same four files on any arm64 Linux machine
# with Docker**: this is the whole recipe, and it asks the machine for
# nothing but Docker with buildx. It makes three Docker images, each from inputs named
# by a hash or a date (the Dockerfiles say which): the pod's (`todayd-pod`,
# from pod/Dockerfile and the repo), the embedding service's (`todayd-embed`,
# pod/embed) and the packing tools' with the kernel (`todayd-pack`, ./pack).
# Then it hands the first two's files to the third, which packs them
# (pack/pack.sh). `--no-cache` builds the images from nothing, for someone
# checking a published hash. Prints the files' sha256 and, last, the folder.
# A folder that exists is kept as it is.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
out="$HOME/sandbox"
build_flags=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --no-cache) build_flags+=(--no-cache); shift ;;
    --out) out="${2:?--out <folder>}"; shift 2 ;;
    *) sed -n 2,33p "$0" >&2; exit 2 ;;
  esac
done
[[ "$(uname -m)" == aarch64 ]] || { echo "The sandbox's image is arm64: build it on an arm64 machine." >&2; exit 1; }

# Docker as this user, or through sudo where the user isn't in its group.
if docker info >/dev/null 2>&1; then docker=(docker); else docker=(sudo docker); fi
# The Dockerfiles need BuildKit (a kept folder for Cargo, a download checked by its hash).
"${docker[@]}" buildx version >/dev/null 2>&1 || { echo "Docker here has no buildx: install it (Debian and Ubuntu: the docker-buildx package)." >&2; exit 1; }

# A control group to build in, for a machine that runs other things: with
# `TODAYD_BUILD_CGROUP` naming one (a slice, where Docker's groups are
# systemd's), the images' build steps and the containers below run under it,
# so its owner's limit on that group's memory stops the build and nothing else.
# The files come out the same with or without it.
group=()
[[ -z "${TODAYD_BUILD_CGROUP:-}" ]] || group=(--cgroup-parent "$TODAYD_BUILD_CGROUP")

echo "Building the pod's, the embedding service's and the tools' images…" >&2
"${docker[@]}" build -q "${group[@]}" "${build_flags[@]}" -f "$repo/pod/Dockerfile" -t todayd-pod "$repo" >/dev/null
"${docker[@]}" build -q "${group[@]}" "${build_flags[@]}" -t todayd-embed "$repo/pod/embed" >/dev/null
"${docker[@]}" build -q "${group[@]}" "${build_flags[@]}" -t todayd-pack "$here/pack" >/dev/null

mkdir -p "$out"
work="$(mktemp -d "$out/.work.XXXXXX")"
trap 'rm -rf "$work"' EXIT
mkdir "$work/in" "$work/image"

echo "Taking the files out of the images…" >&2
container="$("${docker[@]}" create todayd-pod)"
"${docker[@]}" export "$container" >"$work/in/pod.tar"
"${docker[@]}" rm "$container" >/dev/null
# Of the embedding service's image, only the server, the libraries it loads
# and the model: the rest of its base image (most of 1.2 GB) is never run.
"${docker[@]}" run --rm "${group[@]}" --network none --entrypoint sh todayd-embed -c '
  for file in /app/llama-server /app/*.so*; do ldd "$file" 2>/dev/null; done \
    | awk "\$2 == \"=>\" && \$3 ~ /^\\// { print \$3 } \$1 ~ /^\\// { print \$1 }" | sort -u >/tmp/libraries
  tar -c -h -T /tmp/libraries /app /models /etc/passwd /etc/group 2>/dev/null
' >"$work/in/embed.tar"
# The init and the libraries it is linked with, for the initrd.
"${docker[@]}" run --rm "${group[@]}" --network none --entrypoint sh todayd-pod -c '
  ldd /sbin/todayd-init | awk "\$2 == \"=>\" && \$3 ~ /^\\// { print \$3 } \$1 ~ /^\\// { print \$1 }" >/tmp/libraries
  tar -c -h -T /tmp/libraries /sbin/todayd-init 2>/dev/null
' >"$work/in/init.tar"
"${docker[@]}" image inspect -f '{{json .Config}}' todayd-pod >"$work/in/pod.json"
"${docker[@]}" image inspect -f '{{json .Config}}' todayd-embed >"$work/in/embed.json"

# In and out as archives through the pipe, with no folder of this machine
# shown to the container; the initrd's folder a tmpfs (pack.sh says why).
tar -c -C "$work/in" . | "${docker[@]}" run --rm -i "${group[@]}" --network none --tmpfs /initrd todayd-pack | tar -x -C "$work/image"
rm -rf "$work/in"
for file in vmlinuz initrd.img disk.img cmdline sizes; do
  [[ -s "$work/image/$file" ]] || { echo "The packing gave no $file." >&2; exit 1; }
done

sums="$(cd "$work/image" && sha256sum vmlinuz initrd.img cmdline)"
hash="$(sha256sum <<<"$sums" | cut -c1-12)"
{
  cat "$work/image/sizes"
  echo "$sums"
  (cd "$work/image" && sha256sum disk.img)
} >&2
if [[ -d "$out/$hash" ]]; then
  echo "Already made: the same image as before." >&2
else
  mv "$work/image" "$out/$hash"
fi
echo "$out/$hash"
