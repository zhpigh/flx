# SPDX-License-Identifier: Apache-2.0
# OpenWrt / ImmortalWrt package definition for flx (static musl + <300 KB router WebUI).
# Supported architectures: aarch64, x86_64, armv7 (arm), mipsel, riscv64.

include $(TOPDIR)/rules.mk

PKG_NAME:=flx
PKG_VERSION:=0.1.0
PKG_RELEASE:=1

PKG_SOURCE_PROTO:=git
PKG_SOURCE_URL:=https://github.com/zhpigh/flx.git
PKG_SOURCE_VERSION:=v$(PKG_VERSION)
PKG_LICENSE:=Apache-2.0
PKG_LICENSE_FILES:=LICENSE
PKG_MAINTAINER:=flx Contributors <maintainers@flx.dev>

PKG_BUILD_DEPENDS:=rust/host
PKG_BUILD_PARALLEL:=1

include $(INCLUDE_DIR)/package.mk

ifeq ($(ARCH),aarch64)
  FLX_RUST_TARGET:=aarch64-unknown-linux-musl
else ifeq ($(ARCH),x86_64)
  FLX_RUST_TARGET:=x86_64-unknown-linux-musl
else ifeq ($(ARCH),arm)
  FLX_RUST_TARGET:=armv7-unknown-linux-musleabihf
else ifeq ($(ARCH),mipsel)
  FLX_RUST_TARGET:=mipsel-unknown-linux-musl
else ifeq ($(ARCH),riscv64)
  FLX_RUST_TARGET:=riscv64gc-unknown-linux-musl
else
  $(error Unsupported OpenWrt target ARCH: $(ARCH))
endif

define Package/flx
  SECTION:=net
  CATEGORY:=Network
  SUBMENU:=Web Servers/Proxies
  TITLE:=flx - Calm, AI-governed transparent proxy daemon & WebUI
  URL:=https://github.com/zhpigh/flx
  DEPENDS:=@(aarch64||x86_64||arm||mipsel||riscv64) +ca-bundle +kmod-nft-tproxy +kmod-tun
endef

define Package/flx/description
  flx is a single-binary, Apache-2.0 network tunnel and AI-lease governance
  daemon built in Rust with a <300 KB zero-build router WebUI and fw4 nftables
  TProxy transparent proxy integration.
endef

define Package/flx/conffiles
/etc/config/flx
endef

define Build/Compile
	( cd $(PKG_BUILD_DIR) && \
	  CARGO_NET_OFFLINE=true \
	  RUSTFLAGS="-C target-feature=+crt-static -C link-arg=-s" \
	  cargo build --release --locked --target $(FLX_RUST_TARGET) -p flx-cli )
endef

define Package/flx/install
	$(INSTALL_DIR) $(1)/usr/bin
	$(INSTALL_BIN) $(PKG_BUILD_DIR)/target/$(FLX_RUST_TARGET)/release/flxctl $(1)/usr/bin/flxctl

	$(INSTALL_DIR) $(1)/www/flx
	$(CP) $(PKG_BUILD_DIR)/clients/router-webui/public/* $(1)/www/flx/

	$(INSTALL_DIR) $(1)/etc/init.d
	$(INSTALL_BIN) ./files/flx.init $(1)/etc/init.d/flx

	$(INSTALL_DIR) $(1)/etc/config
	$(INSTALL_CONF) ./files/flx.config $(1)/etc/config/flx

	$(INSTALL_DIR) $(1)/usr/share/nftables.d/table-post
	$(INSTALL_DATA) ./files/99-flx-tproxy.nft $(1)/usr/share/nftables.d/table-post/99-flx-tproxy.nft
endef

$(eval $(call BuildPackage,flx))
