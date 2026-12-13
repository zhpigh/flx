# flx macOS Native Client (`FlxMacApp`)

Pure native macOS 14+ SwiftUI + AppKit menu bar and desktop control panel for `flx` — zero Electron, zero WebView, zero third-party SPM dependencies.

## Architecture

- **`FlxClientCore`** (pure Swift library, 100% unit & UDS E2E testable via `swift test`):
  - `UdsRpcClient.swift` + `UdsRpcClient+Methods.swift`: Native POSIX `AF_UNIX` JSON-RPC 2.0 client reading `0600` capability tokens (`FLX_SOCKET` / `FLX_TOKEN_FILE`, defaulting to `/tmp/flx.sock` & `/tmp/flx.token`) and consuming `flx-daemon`'s two-layer `ResponseEnvelope`.
  - `GlobalLocaleStore.swift` + `BCP47Resolver.swift` + `UiCopyCatalog.swift`: Loads `locales/manifest.json` (200 global languages) and lazy-loads all 26 Tier-1/2 packs under `locales/*.json` with explicit BCP-47 fallback (`zh-TW`/`zh-HK`/`zh-MO` -> `zh-Hant` -> `en`, never `zh-Hans`), RTL direction support, and anti-lost native endonym search.
  - `ThemeController.swift`: Six-mode theme controller (`system | light | dark | midnight | warm-paper | high-contrast`) persisting strictly the user preference (never overwritten by derived appearance) with 1:1 `design/tokens/tokens.json` color tokens and WCAG contrast compliance across all 5 solid palettes.
  - `AppViewModel.swift`: Deterministic `@MainActor` state machine with monotonic `state_version` incremental refresh (0 redundant UI updates), 4-second offline grace debounce, instant auto-save preferences, and 1-click human preemption.
- **`FlxMacApp`** (native macOS executable):
  - `MenuBarExtra` resident menu bar + main control window (`Cmd+\` toggles docked 360pt right inspector).
  - Synchronous zero-FOUC `NSWindow.backgroundColor` and live `NSApp.effectiveAppearance` observation (`WindowZeroFoucHelper.swift`).
  - Exact 68pt left navigation rail aligned with macOS traffic lights (`8+52+8`), 3:1 Calm Computing primary control stage, empty-state subtraction for zero AI leases, monochrome 1.5pt-weight SF Symbols, monospace ISO region capsules, and LTR isolation for technical identifiers in RTL locales.

## Build & Verify

```bash
bash clients/macos/scripts/build-and-verify-macos.sh
```

Pass `--keep-artifacts` to inspect `clients/macos/dist/Flx.app` after verification.
