#!/bin/bash
# Packs a sandbox's image, inside the tools' container (./Dockerfile), for
# pod/aws-nitro/build-image.sh, which says what the four files are.
#
#   in, a tar archive:  pod.tar     the pod's image, as `docker export` gives it
#                       embed.tar   the embedding service: its server, libraries and model
#                       init.tar    todayd-init and the libraries it is linked with
#                       pod.json, embed.json   each image's `.Config`, from `docker image inspect`
#   out, a tar archive: vmlinuz, initrd.img, disk.img, cmdline, sizes
#
# The same input gives the same output, byte for byte, on any machine:
# - every file has one time, EPOCH, on the disk and in the initrd;
# - the disk is made from a tar archive in name order, not from a folder, so
#   nothing of the filesystem the work is done on gets in (a folder brought
#   SELinux's labels from the host, and its own sizes); its id and its
#   directories' seed are fixed;
# - the initrd's folder is a tmpfs (/initrd, from build-image.sh), where a
#   folder's link count, which cpio writes down, is the same everywhere; its
#   files go in by name, numbered again, compressed on one thread;
# - the disk's size is worked out from the files' sizes.
set -euo pipefail
exec 3>&1 1>&2

# 2026-12-01 00:00 UTC. Any time would do; changing it changes every image.
EPOCH=1796083200
# The drivers the init loads, with what they need: that kernel has them as modules.
modules="virtio_pci virtio_blk virtio_net nsm dm_verity ext4"
guest_ip="192.0.2.2/24"
host_ip="192.0.2.1"
block=4096
# The embedding service's user in the guest; the pod's is 1000.
embed_uid=1001
# Fixed, so the same files give the same root hash.
salt="$(printf 'todayd' | sha256sum | cut -d' ' -f1)"
# The filesystem's id and the seed of its directories' hashes: random
# unless given. The first 32 digits of sha256("Todayd disk") and of
# sha256("Todayd seed").
disk_id=11a7d678-1027-6871-1ec7-fbe1a815fca8
disk_seed=84763f9e-7724-0731-e7a8-89031e7089f4

work=/work
mkdir -p "$work/in" "$work/root" "$work/out"
tar -x -C "$work/in"
root="$work/root"

echo "Laying out the pod and the embedding service…"
tar -x -C "$root" --numeric-owner -f "$work/in/pod.tar"
# The folders the init binds /proc, /sys and /dev onto come with the
# embedding service: the root is read-only in the guest.
mkdir -p "$root/embed/proc" "$root/embed/sys" "$root/embed/dev"
tar -x -C "$root/embed" --numeric-owner -f "$work/in/embed.tar"
# A user of its own: its image names none, so it would run as root. It reads
# its model and writes nothing.
echo "embed:x:$embed_uid:$embed_uid::/nonexistent:/usr/sbin/nologin" >>"$root/embed/etc/passwd"
echo "embed:x:$embed_uid:" >>"$root/embed/etc/group"
chown -R "$embed_uid:$embed_uid" "$root/embed/models"

# The agent's Python runs as a user of its own, with no network, through
# this (pod/aws-nitro/init/src/run.rs): root's with the setuid bit, for the pod's
# group alone to start. The pod is told to use it below.
chown 0:1000 "$root/usr/sbin/todayd-run-python"
chmod 4750 "$root/usr/sbin/todayd-run-python"

# The pod's config, told where the embedding service is and to serve its
# API over TLS of its own (only /health is left on the plain port, for the
# host); the service's own, with the folder it runs in, listening inside
# the guest only. The control plane named here (as in src-tauri/hosted.json)
# gives the catalog of credits for Todayd's keys: in the image, so a device
# can't name another. Only the fields the init reads (`ImageConfig` in
# pod/aws-nitro/init/src/main.rs), keys in order, nothing for an empty one:
# what else `docker image inspect` says differs from one Docker to the next,
# and so does how it says "none" (Docker 25 `""`, Docker 29 `null`).
fields='{Env: (.Env // []), User: (.User // ""), Entrypoint: (.Entrypoint // []), Cmd: (.Cmd // []), WorkingDir: (.WorkingDir // ""), Volumes: (.Volumes // {})}'
jq -cS "$fields"' | .Env += ["TODAYD_EMBED_URL=http://127.0.0.1:8080", "TODAYD_TLS_LISTEN=0.0.0.0:7532", "TODAYD_LOCKED=true", "TODAYD_PYTHON_AS=/sbin/todayd-run-python", "TODAYD_SERVICE_KEYS=kms", "TODAYD_CONTROL=https://api.todayd.app"]' \
  "$work/in/pod.json" >"$root/etc/todayd-image.json"
jq -cS "$fields"' | .Env = [(.Env // [])[] | select((startswith("LLAMA_ARG_HOST=") or startswith("LLAMA_ARG_PORT=")) | not)] + ["LLAMA_ARG_HOST=127.0.0.1", "LLAMA_ARG_PORT=8080"] | .User = "embed" | {Root: "/embed", Config: .}' \
  "$work/in/embed.json" >"$root/etc/todayd-beside.json"
printf '127.0.0.1\tlocalhost\n::1\tlocalhost\n' >"$root/etc/hosts"
: >"$root/etc/resolv.conf"
rm -f "$root/.dockerenv"
mv "$work/in/init.tar" "$work/init.tar"
rm -rf "$work/in"

echo "Making the disk and its hash tree…"
# Each file and folder counted in whole blocks, with one more for itself.
megabytes="$(find "$root" -printf '%y %s\n' | awk -v b="$block" '{ n += b; if ($1 == "f") n += int(($2 + b - 1) / b) * b } END { print int((n + 1048575) / 1048576) }')"
embed_megabytes="$(find "$root/embed" -printf '%y %s\n' | awk -v b="$block" '{ n += b; if ($1 == "f") n += int(($2 + b - 1) / b) * b } END { print int((n + 1048575) / 1048576) }')"
# A tenth more than the files, and room for the filesystem itself. No
# journal: the disk is never written.
blocks=$(( (megabytes * 11 / 10 + 32) * 1024 * 1024 / block ))
LC_ALL=C tar -c -C "$root" --sort=name --mtime="@$EPOCH" --numeric-owner --format=gnu \
  --no-xattrs --no-acls --no-selinux -f "$work/root.tar" .
rm -rf "$root"
SOURCE_DATE_EPOCH="$EPOCH" mkfs.ext4 -q -L image -U "$disk_id" -E "hash_seed=$disk_seed" -O ^has_journal \
  -b "$block" -d "$work/root.tar" "$work/out/disk.img" "$blocks"
rm "$work/root.tar"
root_hash="$(veritysetup format --no-superblock --hash=sha256 --salt="$salt" \
  --data-block-size="$block" --hash-block-size="$block" --data-blocks="$blocks" \
  --hash-offset=$(( blocks * block )) "$work/out/disk.img" "$work/out/disk.img" | awk '/^Root hash:/ { print $3 }')"
[[ ${#root_hash} -eq 64 ]] || { echo "veritysetup gave no root hash"; exit 1; }

echo "Packing the initrd…"
initrd=/initrd
grep -q " $initrd tmpfs " /proc/self/mounts || { echo "$initrd must be a tmpfs: docker run --tmpfs $initrd"; exit 1; }
mkdir -p "$initrd/dev" "$initrd/modules"
# The init and the libraries it is linked with, from the pod's image.
tar -x -C "$initrd" --no-same-owner -f "$work/init.tar"
ln -s sbin/todayd-init "$initrd/init"
# The drivers, unpacked, and the order to load them in: each after what it needs.
for module in $modules; do
  modprobe -d /kernel -S "$KERNEL" --show-depends "$module" | awk '$1 == "insmod" { print $2 }'
done | awk '!seen[$0]++' | while read -r file; do
  name="$(basename "$file")"
  name="${name%.zst}"
  zstd -d -q -c "$file" >"$initrd/modules/$name"
  echo "$name" >>"$initrd/modules/order"
done
drivers="$(wc -l <"$initrd/modules/order")"
[[ "$drivers" -gt 0 ]] || { echo "no drivers found for $KERNEL"; exit 1; }
chmod -R u=rwX,go=rX "$initrd"
find "$initrd" -exec touch -h -d "@$EPOCH" {} +
(cd "$initrd" && find . -print0 | LC_ALL=C sort -z | cpio --null -o -H newc --quiet --reproducible -R 0:0) \
  | zstd -T1 -19 -q >"$work/out/initrd.img"

cp "/kernel/lib/modules/$KERNEL/vmlinuz" "$work/out/vmlinuz"
echo "console=ttyS0 panic=1 todayd_verity=$blocks,$root_hash,$salt todayd_ip=$guest_ip todayd_gw=$host_ip" >"$work/out/cmdline"
{
  echo "$megabytes MB of files, $embed_megabytes MB of them the embedding service"
  echo "$(du -m --apparent-size "$work/out/disk.img" | cut -f1) MB disk with its hash tree"
  echo "$(du -k --apparent-size "$work/out/initrd.img" | cut -f1) KB initrd, $drivers drivers"
} >"$work/out/sizes"
tar -c -C "$work/out" vmlinuz initrd.img disk.img cmdline sizes >&3
