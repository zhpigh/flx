<!-- SPDX-License-Identifier: Apache-2.0 -->
# flx for MikroTik RouterOS v7 (`FROM scratch` OCI, < 8 MB)

This image packages only the statically linked musl `flxctl` binary, root CA bundle, and the `< 300 KB` router WebUI on `FROM scratch` so it fits comfortably on low-flash ARM64/ARM/x86 MikroTik routers.

## 1. Build Multi-Arch Scratch Image

```sh
docker buildx build \
  --platform linux/arm64,linux/amd64 \
  -f packaging/routeros-oci/Dockerfile \
  -t ghcr.io/zhpigh/flx-routeros:latest \
  .
```

## 2. One-Shot RouterOS v7 Deployment

```rsc
/interface/veth/add name=veth-flx address=172.17.0.2/24 gateway=172.17.0.1
/interface/bridge/port/add bridge=docker interface=veth-flx
/container/mounts/add name=flx-etc src=/usb1/flx/etc dst=/etc/flx
/container/envs/add name=flx-env key=FLX_MODE value=rule
/container/add remote-image=ghcr.io/zhpigh/flx-routeros:latest \
    interface=veth-flx root-dir=/usb1/flx/root mounts=flx-etc \
    envlist=flx-env start-on-boot=yes logging=yes
/container/start 0
```

Open `http://172.17.0.2:9090/` to access the embedded router WebUI (`800x640` compact-ready, 6 themes, 200-locale selector, zero external CDN).
