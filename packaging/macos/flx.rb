# SPDX-License-Identifier: Apache-2.0
# Homebrew Formula template for flx CLI & daemon.

class Flx < Formula
  desc "Calm, AI-governed network tunnel daemon and CLI"
  homepage "https://github.com/zhpigh/flx"
  url "https://github.com/zhpigh/flx/archive/refs/tags/v0.1.0.tar.gz"
  license "Apache-2.0"
  head "https://github.com/zhpigh/flx.git", branch: "main"

  depends_on "rust" => :build

  def install
    system "cargo", "install", *std_cargo_args(path: "crates/flx-cli")
  end

  service do
    run [
      opt_bin/"flxctl",
      "--socket", var/"run/flx/flx.sock",
      "--token-file", var/"run/flx/flx.token",
      "daemon",
      "--profile", var/"flx/profile.json",
      "--confirm-ms", "10000"
    ]
    keep_alive true
    working_dir var/"flx"
    log_path var/"log/flx-daemon.log"
    error_log_path var/"log/flx-daemon.err.log"
  end

  test do
    assert_match "flxctl", shell_output("#{bin}/flxctl --help")
  end
end
