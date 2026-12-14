# flx macOS All-in-One Native Client (`Flx.app`)

Pure native macOS 14+ SwiftUI + AppKit all-in-one `< 6 MB` application embedding the real Rust `flxctl` daemon (`Contents/Helpers/flxctl`) — zero Electron, zero WebView, zero third-party SPM dependencies.

## Architecture

- **`FlxClientCore`** (pure Swift library, 100% unit & real cross-process UDS E2E testable via `swift test`):
  - `EmbeddedDaemonManager.swift`: Locates `Flx.app/Contents/Helpers/flxctl` (or `FLX_DAEMON_BIN` / `FLX_LIVE_DAEMON_BIN`), launches `flxctl daemon` in a `0700` runtime directory with `--mixed-listen 127.0.0.1:0` (never passes `--sysproxy`), waits for `0600` UDS socket + capability token readiness with bounded timeout, and performs graceful `SIGTERM` (`SIGKILL` fallback) shutdown with zero leftover processes or socket/token files.
  - `UdsRpcClient.swift` + `UdsRpcClient+Methods.swift`: Native POSIX `AF_UNIX` JSON-RPC 2.0 client covering core control-plane, Wave 5 (`heal.run`, `mesh.status`, `mesh.peers`, `mesh.expose`, `nodes.import` with `legacy_warnings`), and Wave 6 (`sysproxy.status`, `isolated_proxy.*`).
  - `GlobalLocaleStore.swift` + `BCP47Resolver.swift` + `UiCopyCatalog.swift` + `UiCopyCatalogWave56.swift`: 200-language manifest, 26 Tier-1/2 packs, explicit BCP-47 fallback, RTL mirroring, and native endonym search.
  - `ThemeController.swift`: Six-mode theme controller (`system | light | dark | midnight | warm-paper | high-contrast`) 1:1 aligned with `design/tokens/tokens.json` and WCAG contrast contracts.
  - `AppViewModel.swift` + `AppViewModel+Wave56.swift`: Deterministic `@MainActor` state machine with monotonic `state_version` deduplication, 4s offline grace debounce, instant auto-save preferences, and 1-click human preemption.
- **`FlxMacApp`** (native macOS executable):
  - `MenuBarExtra` resident menu bar + main control window (`Cmd+\` toggles docked 360pt right inspector, `Cmd+I` opens universal paste-to-import sheet).
  - Wave 5/6 inspector sections: `HealInspectorSection` (End-State Truth gated), `MeshInspectorSection` (Ed25519 fingerprint LTR isolation, MagicDNS, peers, Subnet Router / Exit Node, default-deny `PortExposureAcl`), `ImportSheetView` (all formats + amber `legacy_warnings`), and read-only `SysProxyStatusSection`.
  - Headless 2x Retina SwiftUI screenshot exporter (`--render-evidence <dir>`).

## Build & Verify

```bash
bash clients/macos/scripts/build-and-verify-macos.sh
```

- Pass `--render-evidence` to regenerate the 6 2x Retina screenshots under `clients/macos/evidence/`.
- Pass `--keep-artifacts` to inspect `clients/macos/dist/Flx.app` after verification.
