# The pod's image (docs/areas/pod.md). Built from the repo root, which holds
# the workspace, by pod/start.sh (or `docker compose -f pod/compose.yaml up -d --build`).

# Both base images are named by digest and Debian's packages come from the
# archive's snapshot of one day, so the same checkout builds the same files
# whenever and wherever it is built (docs/areas/private-pod.md, "The image,
# the same from any machine"). A newer compiler or newer packages are a new
# digest or date here, in a commit.
# Rust 1.100.0, as `rust:1-trixie` was on 2026-11-24.
FROM rust:1-trixie@sha256:1f65e0abcce9b449f9533df5994f2a62391059196c481a09b8e1b522dd6d75af AS build
WORKDIR /build
# The workspace's manifests and the crates the pod needs. The app's and the
# MCP server's sources come too, only because Cargo reads every member of
# the workspace; they are not compiled. Dockerfile.dockerignore keeps everything else out,
# journals above all.
COPY Cargo.toml Cargo.lock ./
COPY core core
COPY pod pod
# Its build script too: without it Cargo warns that the manifest's
# build dependency (tauri-build) is unused.
COPY src-tauri/Cargo.toml src-tauri/build.rs src-tauri/
COPY src-tauri/src src-tauri/src
COPY mcp mcp
# FEATURES=demo adds the test template's demo plugin (pod/start.sh does).
ARG FEATURES=""
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/target \
    cargo build --release --locked -p todayd-pod -p todayd-nitro-init ${FEATURES:+--features "todayd-pod/$FEATURES"} \
    && cp target/release/todayd-pod target/release/todayd-init target/release/todayd-run-python /usr/local/bin/

FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
# Certificates for the plugins' HTTPS calls; time zones so the pod's "today"
# follows TZ; git, git-lfs and ssh for a journal kept in a git repo
# (docs/areas/storage.md); Python, standard library only, for the agent's
# python skill (docs/areas/agent.md).
# The snapshot's day is the newest packages this image has: move it on for
# a security fix (the base image's own are of 2026-11-23). Gone after the
# install: what apt and dpkg write of the hour they ran.
# /etc/gitconfig is written here as git-lfs's package writes it, its four
# lines in one order: the package's own order differs from one install to
# the next.
ARG SNAPSHOT=20261212T000000Z
RUN sed -i -e "s|http://deb.debian.org/debian-security|http://snapshot.debian.org/archive/debian-security/$SNAPSHOT|" \
        -e "s|http://deb.debian.org/debian$|http://snapshot.debian.org/archive/debian/$SNAPSHOT|" /etc/apt/sources.list.d/debian.sources \
    && apt-get -o Acquire::Check-Valid-Until=false update \
    && apt-get install -y --no-install-recommends ca-certificates tzdata git git-lfs openssh-client python3 \
    && printf '[filter "lfs"]\n\tclean = git-lfs clean -- %%f\n\tsmudge = git-lfs smudge -- %%f\n\tprocess = git-lfs filter-process\n\trequired = true\n' >/etc/gitconfig \
    && rm -rf /var/lib/apt/lists/* /var/log/apt /var/log/dpkg.log /var/log/alternatives.log /var/cache/ldconfig/aux-cache
# useradd writes the day into /etc/shadow, a password's last change: a fixed
# day (2026-12-01), not the build's. An argument, so the pod's own
# environment doesn't get it.
ARG SOURCE_DATE_EPOCH=1796083200
RUN useradd --uid 1000 --create-home todayd \
    && mkdir /journal /data \
    && chown todayd:todayd /journal /data
COPY --from=build /usr/local/bin/todayd-pod /usr/local/bin/todayd-pod
# PID 1 when the image runs as a Nitro Sandbox (pod/aws-nitro/, docs/areas/private-pod.md);
# unused in Docker.
COPY --from=build /usr/local/bin/todayd-init /sbin/todayd-init
# In a private pod's guest the agent's Python runs through this, as the user
# below with no network (pod/aws-nitro/init/src/run.rs). pod/aws-nitro/build-image.sh
# makes it root's with the setuid bit; here it is an ordinary file, unused.
COPY --from=build /usr/local/bin/todayd-run-python /sbin/todayd-run-python
RUN useradd --uid 1002 --no-create-home --shell /usr/sbin/nologin todayd-python
USER todayd
# glibc's allocator, told to give back what the pod frees
# (docs/epics/private-pod-memory.md, PM-3): two pools rather than eight a
# core; a buffer of 1 MB or more had from the system and returned when
# freed; the heap's top trimmed above 16 MB. In a sandbox, memory kept and
# unused is memory the embedding service can't have.
ENV TODAYD_JOURNAL=/journal \
    TODAYD_DATA=/data \
    TODAYD_LISTEN=0.0.0.0:7531 \
    MALLOC_ARENA_MAX=2 \
    MALLOC_MMAP_THRESHOLD_=1048576 \
    MALLOC_TRIM_THRESHOLD_=16777216
VOLUME ["/journal", "/data"]
EXPOSE 7531
HEALTHCHECK --interval=30s --timeout=5s CMD ["todayd-pod", "health"]
ENTRYPOINT ["todayd-pod"]
CMD ["serve"]
