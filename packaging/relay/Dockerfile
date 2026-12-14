# SPDX-License-Identifier: Apache-2.0
# Ultra-minimal single-binary self-hosted flx ciphertext relay (< 5 MB scratch image).
# Final stage uses `FROM scratch` containing strictly:
#   1. Static musl `flxctl` binary (opt-level="z" + LTO + strip)
#   2. Root CA certificate bundle

ARG RUST_VERSION=1.85
ARG TARGET_TRIPLE=x86_64-unknown-linux-musl

FROM --platform=$BUILDPLATFORM rust:${RUST_VERSION}-alpine AS builder
ARG TARGET_TRIPLE

RUN apk add --no-cache musl-dev ca-certificates

WORKDIR /src
COPY . .

RUN rustup target add "${TARGET_TRIPLE}" && \
    RUSTFLAGS="-C target-feature=+crt-static -C link-arg=-s" \
    cargo build --profile release-cli --locked --target "${TARGET_TRIPLE}" -p flx-cli --bin flxctl && \
    install -Dm0755 "target/${TARGET_TRIPLE}/release-cli/flxctl" /out/flxctl && \
    mkdir -p /out/etc/ssl/certs && \
    cp /etc/ssl/certs/ca-certificates.crt /out/etc/ssl/certs/ca-certificates.crt

FROM scratch

LABEL org.opencontainers.image.title="flx Zero-Storage Ciphertext Relay" \
      org.opencontainers.image.description="Minimal static musl flxctl relay (zero disk persistence, SHA-256 token hash only, < 5 MB)" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.source="https://github.com/zhpigh/flx"

COPY --from=builder /out/flxctl /flxctl
COPY --from=builder /out/etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt

ENV SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt

EXPOSE 443/tcp

ENTRYPOINT ["/flxctl", "relay", "--listen", "0.0.0.0:443", "--resume-grace-secs", "30"]
