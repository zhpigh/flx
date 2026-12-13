# SPDX-License-Identifier: Apache-2.0
# MikroTik RouterOS v7 ultra-minimal OCI container image (< 8 MB target).
# Final stage uses `FROM scratch` containing strictly:
#   1. Static musl `flxctl` binary (stripped + LTO)
#   2. Root CA certificate bundle
#   3. < 300 KB zero-build router WebUI static assets

ARG RUST_VERSION=1.83
ARG TARGET_TRIPLE=aarch64-unknown-linux-musl

FROM --platform=$BUILDPLATFORM rust:${RUST_VERSION}-alpine AS builder
ARG TARGET_TRIPLE

RUN apk add --no-cache musl-dev ca-certificates

WORKDIR /src
COPY . .

RUN rustup target add "${TARGET_TRIPLE}" && \
    RUSTFLAGS="-C target-feature=+crt-static -C link-arg=-s" \
    cargo build --release --locked --target "${TARGET_TRIPLE}" -p flx-cli && \
    install -Dm0755 "target/${TARGET_TRIPLE}/release/flxctl" /out/flxctl && \
    mkdir -p /out/www && \
    cp -a clients/router-webui/public/. /out/www/ && \
    mkdir -p /out/etc/ssl/certs /out/run/flx /out/var/lib/flx && \
    cp /etc/ssl/certs/ca-certificates.crt /out/etc/ssl/certs/ca-certificates.crt

FROM scratch

LABEL org.opencontainers.image.title="flx RouterOS OCI" \
      org.opencontainers.image.description="Minimal static musl flx daemon + router WebUI for MikroTik RouterOS v7 (< 8 MB)" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.source="https://github.com/zhpigh/flx"

COPY --from=builder /out/flxctl /flxctl
COPY --from=builder /out/etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=builder /out/www /www/flx
COPY --from=builder /out/run/flx /run/flx
COPY --from=builder /out/var/lib/flx /var/lib/flx

ENV SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt \
    FLX_SOCKET=/run/flx/flx.sock

EXPOSE 9090/tcp 10808/tcp 10809/tcp 10810/tcp 10810/udp

# Flags aligned strictly with `crates/flx-cli/src/args.rs` (`--socket`, `--token-file`, `daemon --profile --confirm-ms`).
# Static router WebUI assets are bundled under /www/flx for companion HTTP serving.
ENTRYPOINT ["/flxctl", "--socket", "/run/flx/flx.sock", "--token-file", "/run/flx/flx.token", "daemon", "--profile", "/etc/flx/profile.json", "--confirm-ms", "10000"]
