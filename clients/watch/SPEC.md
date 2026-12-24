<!-- SPDX-License-Identifier: Apache-2.0 -->
# flx Smart Watch Companion Specification (Wave 18B)

Unified minimalist wrist architecture shared by:
- **watchOS** (`Sources/FlxWatchCore`, `Sources/FlxWatchApp`, `Tests/FlxWatchTests`)
- **Wear OS** (`wearos/FlxWearOsCompanion.kt`)
- **HarmonyOS Watch** (`harmony-watch/FlxHarmonyWatchPage.ets`)

## Core Invariants
1. **OLED Pure Black Surface**: `#000000` canvas, `#58A6FF` accent, `#3FB950` connected, `#F59E0B` pending approval, `#E5484D` reject; zero emoji, zero bare trash icons.
2. **Watch-Face Dial Indicator**: Displays live connection dot, active exit ISO code (`AUTO` / `JP` / `SG`), current foreground mode (`RULE` | `GLOBAL`), RTT, and pending approval badge.
3. **1-Tap Controls**:
   - Tunnel Connect / Disconnect (`tunnel.start` / `tunnel.stop`)
   - Pure 2-mode switch: `rule` | `global` (`mode.set`)
   - Pinned default exit: `Auto Select (Fastest)` (`auto:fastest`) skipping info banner placeholders (`node.select`)
4. **Wrist Mesh Approval & Sovereignty**:
   - First-time peer pairing confirmation directly on the wrist (`Approve` / `Reject` -> `pair.approve`)
   - Subscription sovereignty owner decision (`nodes_only` / `full` / `reject` -> `sub.share.decide`, summary-only default)
   - On-demand permanent pair code rotation (`pair.regenerate`).
