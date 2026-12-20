# syntax=docker/dockerfile:1.7
# The tools that pack a sandbox's image (pod/aws-nitro/build-image.sh;
# docs/areas/private-pod.md, "The image, the same from any machine"), and the
# guest's kernel. Everything here is named by a hash or a date, so the
# packing writes the same bytes on any arm64 machine with Docker: the
# base image by digest, Debian's packages from the archive's snapshot of one
# day, Amazon Linux 2023's kernel package by its
# sha256. This image itself need not come out the same twice; what it packs
# must.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
ARG SNAPSHOT=20261212T000000Z
# e2fsprogs makes the disk from a tar archive, through libarchive; cryptsetup
# its hash tree; cpio and zstd the initrd; kmod the drivers' order; rpm2cpio
# opens the kernel's package; jq writes the two config files.
RUN sed -i -e "s|http://deb.debian.org/debian-security|http://snapshot.debian.org/archive/debian-security/$SNAPSHOT|" \
        -e "s|http://deb.debian.org/debian$|http://snapshot.debian.org/archive/debian/$SNAPSHOT|" /etc/apt/sources.list.d/debian.sources \
    && apt-get -o Acquire::Check-Valid-Until=false update \
    && apt-get install -y --no-install-recommends e2fsprogs libarchive13t64 cryptsetup-bin cpio zstd kmod rpm2cpio jq \
    && rm -rf /var/lib/apt/lists/*
# The guest's kernel and its drivers: the package the host runs, from
# Amazon's own store, where a package is kept under its sha256.
ARG KERNEL=6.18.62-127.179.amzn2023.aarch64
ARG KERNEL_SHA256=2eb93525bd1cf8e7e0ff5712cd7bd86a026dfdb207e2c3acf35c32afa0a2d301
ADD --checksum=sha256:${KERNEL_SHA256} \
    https://cdn.amazonlinux.com/al2023/blobstore/${KERNEL_SHA256}/kernel6.18-${KERNEL}.rpm /kernel.rpm
RUN mkdir /kernel && cd /kernel \
    && rpm2cpio /kernel.rpm | cpio -idm --quiet "./lib/modules/*" \
    && depmod -b /kernel "$KERNEL" \
    && rm /kernel.rpm
ENV KERNEL=$KERNEL
COPY pack.sh /pack.sh
ENTRYPOINT ["/pack.sh"]
