# flx macOS All-in-One Native Client (`flx.app`)

Pure Apple-native macOS 14+ SwiftUI + AppKit all-in-one `<= 5 MB` application embedding the real Rust `flxctl` daemon (`Contents/Helpers/flxctl`) — zero Electron, zero WebView, zero third-party SPM dependencies.

## Architecture

- **`FlxClientCore`** (pure Swift library, 100% unit & real cross-process UDS E2E testable via `swift test`):
  - `EmbeddedDaemonManager.swift`: Locates `flx.app/Contents/Helpers/flxctl` (or `FLX_DAEMON_BIN` / `FLX_LIVE_DAEMON_BIN`), launches `flxctl daemon` in a `0700` runtime directory with `--mixed-listen 127.0.0.1:0` (never passes `--sysproxy`), waits for `0600` UDS socket + capability token readiness, and performs graceful shutdown with zero residual processes or files.
  - `UdsRpcClient.swift` + `+Methods` / `+Wave8` / `+Wave10`: Native POSIX `AF_UNIX` JSON-RPC 2.0 client covering core control-plane, subscription fetch (`sub.fetch`), concurrent TCP latency probing (`nodes.test_latency`), node removal (`nodes.remove`), Human-only system proxy apply (`sysproxy.apply`), live traffic telemetry (`traffic.stats`), Liquid Mesh pairing/policy, and self-heal (`heal.run`).
  - `GlobalLocaleStore.swift` + `BCP47Resolver.swift` + `UiCopyCatalog.swift` + `UiCopyCatalogIntl.swift`: 200-language manifest, 26 Tier-1/2 packs, explicit BCP-47 fallback, RTL mirroring, and native endonyms.
  - `ThemeController.swift`: Three-mode macOS appearance controller (`system | light | dark`) with live OS appearance observation and legacy theme migration.
  - `AppViewModel.swift` + `+Wave56` / `+Wave8` / `+Wave10`: Deterministic `@MainActor` state machine with monotonic `state_version` deduplication, 4s offline grace debounce, instant auto-save preferences, and 1-click human preemption.
- **`FlxMacApp`** (100% pure Apple-native macOS executable):
  - `MainControlWindow.swift`: Native `NavigationSplitView` + `.listStyle(.sidebar)` (`Connect`, `My Devices`, `Settings`), unified window toolbar (`.windowToolbarStyle(.unified)`), `.searchable`, and native `.sheet` modals (`AddNodeSheetView`, `PairDeviceSheetView`).
  - `ConnectView.swift`, `DevicesView.swift`, `SettingsView.swift`: Native `Form.formStyle(.grouped)`, `Toggle.toggleStyle(.switch)`, `Picker.pickerStyle(.segmented)` / `.menu`, `ContentUnavailableView`, and `DisclosureGroup` using macOS semantic colors and materials.
  - `MenuBarPopoverView.swift`: Native 280pt `MenuBarExtra` window popover with small native switch, segmented routing mode, hoverable top-5 quick-switch nodes, and `.borderless` actions.
  - `EvidenceScreenshotExporter.swift`: Offscreen real `NSWindow` + `NSHostingController` 2x Retina screenshot exporter (`--render-evidence <dir>`).

## Build & Verify

```bash
CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2 bash clients/macos/scripts/build-and-verify-macos.sh --render-evidence
```

- Pass `--render-evidence` to regenerate the 6 2x Retina screenshots under `clients/macos/evidence/`.
- Pass `--keep-artifacts` to inspect `clients/macos/dist/flx.app` after verification.
