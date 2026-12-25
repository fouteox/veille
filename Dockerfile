# syntax=docker/dockerfile:1

FROM --platform=$BUILDPLATFORM node:26-trixie-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e AS dashboard
WORKDIR /src/dashboard
COPY dashboard/package.json dashboard/package-lock.json ./
RUN npm ci --ignore-scripts
COPY dashboard ./
COPY protocol ../protocol
RUN npm run build

FROM rust:1.100-slim-trixie@sha256:bdf548b9314415469f081d13981d641e7720fb716ca288af2006993cdf8fd819 AS toolchain
# Debian removes the old versions of its packages: a pinned one would soon be missing.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install --yes --no-install-recommends build-essential cmake \
    && rm -rf /var/lib/apt/lists/*

# The licenses of the libraries ask to come with the program that contains them.
FROM toolchain AS cargo-about
RUN cargo install --locked --features cli cargo-about@0.9.3

FROM toolchain AS build
COPY --from=cargo-about /usr/local/cargo/bin/cargo-about /usr/local/cargo/bin/
WORKDIR /src
COPY LICENSE Cargo.toml Cargo.lock about.toml about.hbs ./
COPY .cargo .cargo
COPY crates crates
COPY --from=dashboard /src/dashboard/build dashboard/build
# Linked with everything it needs, the program is alone in the image.
ENV RUSTFLAGS="-C target-feature=+crt-static"
# Without "target" at the end: the CI would send it to its cache, for nothing.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    target="$(rustc --print host-tuple)" \
    && cargo build --release --locked --target "$target" \
    && install -D "target/$target/release/veille" /image/usr/local/bin/veille \
    && install -Dm644 LICENSE /image/usr/share/licenses/veille/LICENSE \
    && install -Dm644 dashboard/build/licenses.md /image/usr/share/licenses/veille/dashboard.md \
    && install -Dm644 /usr/share/doc/libc6-dev/copyright /image/usr/share/licenses/veille/glibc \
    && install -Dm644 /usr/share/common-licenses/LGPL-2.1 /image/usr/share/licenses/veille/LGPL-2.1 \
    && install -Dm644 "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" /image/usr/share/licenses/veille/rust.html \
    && cargo about generate --manifest-path crates/veille-server/Cargo.toml --locked --fail about.hbs --output-file /image/usr/share/licenses/veille/libraries.md \
    && mkdir -p /image/run/veille /image/var/lib/veille \
    && rm -r target

FROM scratch
COPY --from=build /image /
# Closed until Docker publishes its ports, the network of the container needs no other limit.
ENV PATH=/usr/local/bin \
    VEILLE_LISTEN=0.0.0.0:8345 \
    VEILLE_RELAY_LISTEN=0.0.0.0:8443
EXPOSE 8345 8443
# Every 5 seconds until it is ready, then rarely.
HEALTHCHECK --start-period=30s --interval=30s --timeout=3s CMD ["veille", "health"]
# Root opens the socket and the volume, then the program becomes an account without any right.
ENTRYPOINT ["veille"]
