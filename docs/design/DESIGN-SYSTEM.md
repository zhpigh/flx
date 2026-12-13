# flx Design System

> Calm Computing, Architectural Restraint, Zero Demo Feel.
> A universal, future-facing VPN design language engineered for human clarity and AI agent governance across five device classes and all world languages.

---

## 1. Design Philosophy

`flx` is precision network infrastructure you live inside every day. Great infrastructure never begs for attention: it feels like a calibrated instrument—quiet when healthy, surgical when diagnosing a fault, and instantaneously legible when an autonomous AI agent borrows a scoped route.

Our visual language combines **Calm Computing** with the **3:1 Primary-to-Secondary Visual Weight Ratio** proven in low-density precision tools (Linear, Tailscale, `bot:emo`):

1. **3:1 Visual Weight Ratio (Zero 2x2 Equal Card Grids)**:
   - **Primary Control Stage (~75% visual weight)**: Spacious upper stage holding only the essential connection focal group—a minimal precision status ring, bold `28–36px` exit & connection title, a single `tabular-nums` real latency/quality line, the singular high-contrast primary power CTA, and the tactile three-state segmented mode capsule (`Smart / Global / Direct`).
   - **Quiet Secondary Hairline Rows (~25% visual weight)**: Below the primary stage, secondary metadata (exit quality breakdown, active AI temporary leases) sits flat in clean `1px` hairline rows. Never build 2x2 equal-weight metric card grids, decorative world maps, or animated traffic wave charts.
2. **Empty-State Subtraction**:
   - When active AI temporary leases drop to zero, **never draw a large dashed box or placeholder illustration**. Collapse the entire section into one quiet `1px` hairline status row (`None active`).
3. **Precision Instrument Craft**:
   - Symmetrical four-side spacing (`<= 1px` variance), crisp `tabular-nums` alignment across every numeric value, and ultra-subtle grounding in Light Mode (`1px` hairline + `0 1px 2px rgba(0, 0, 0, 0.04)` only—never heavy blurred drop shadows).
4. **Human Supremacy over AI Leases**:
   - AI agents run inside isolated local proxy ports (`127.0.0.1:10809`) with bounded temporary leases indicated by restrained amber (`#D97706` / `#F59E0B`). Humans always retain single-click **Preempt & Rollback**.

---

## 2. Visual Constitution (Non-Negotiable Subtraction Laws)

Every surface, component, and prototype in `flx` obeys five hard laws enforced by automated gates:

### Law 1 — Zero Cartoon or Flag Emoji
- **Zero emoji anywhere in UI chrome, code, or copy**: no pictographs (`U+1F300..U+1FAFF`, `U+2600..U+27BF`) and **zero regional flag emoji** (`U+1F1E6..U+1F1FF`).
- **Regions & Countries**: Represented strictly as monospace **ISO 3166-1 alpha-2 capsules** (`JP`, `US`, `SG`, `DE`, `HK`, `NL`) paired with localized city/region labels.

### Law 2 — Unified 1.5px Monochrome Linear SVG Iconography
- Single icon grammar across the entire product: `stroke-width="1.5"`, `stroke-linecap="round"`, `stroke-linejoin="round"`, `fill="none"`, `stroke="currentColor"`.
- Strict size tiers:
  - **Desktop / Mobile / Router / Extension**: `16px`, `18px`, `20px`.
  - **TV (10-foot)**: `28px`, `32px`, `36px`.

### Law 3 — Single Brand Accent & Singular Primary CTA
- **One restrained cold accent**: Stardust Blue (`#2F6FEB` Light / `#58A6FF` Obsidian Dark).
- **Strictly forbidden**: rainbow gradients, neon glows, generic AI purple-pink gradients.
- **One high-contrast primary CTA per screen**. Latency, protocol (`VLESS`, `Hysteria2`, `WireGuard`), counts, and quality metadata use quiet neutral capsules (`--color-bg-subtle`).

### Law 4 — Zero Card-in-Card & Instant Auto-Save
- Never nest bordered cards inside bordered cards.
- Consumer settings (theme, language, routing mode, exit node, DNS toggles) **auto-save immediately**—zero redundant "Save" buttons.
- Engineering parameters (MTU, DoH endpoint, Multiplex, FakeIP subnet) stay tucked inside a collapsible **Advanced** disclosure.
- Single entry point per capability on any screen.

### Law 5 — Zero Flicker & Restrained Micro-Interactions
- **0.0000% idle pixel flicker**: When stationary, consecutive PNG frames 3,000 ms apart have `0` differing pixels.
- **Zero `infinite` CSS animations**: No pulsing dots, no breathing rings, no looping spinners.
- **Micro-interactions only**: `150ms cubic-bezier(0.2, 0, 0, 1)` (`120–180ms` range) for segmented thumb glide, switch tactile damping, and row press—settling cleanly with `0` active animations at rest.
- **Deterministic DOM rendering**: Driven by `renderSignature` + keyed in-place DOM reconciliation; feeding two equivalent state frames causes strictly `0` DOM mutations.

---

## 3. Tri-State Theme System (`System / Light / Dark`) & Zero-FOUC Contract

### 3.1 Tri-State Behavior
- Supported modes: **`system` (default)**, **`light`**, **`dark`**.
- In `system` mode, the client subscribes live to `window.matchMedia('(prefers-color-scheme: dark)')` and switches instantaneously with zero reload.
- Switching between `System / Light / Dark` persists immediately with no "Save" button.

### 3.2 First-Paint Zero-FOUC Inline Contract & Atomic Theme Switching
To guarantee **0ms FOUC (zero white flash)** when launching in Dark or System-Dark mode:

1. **Web / WebView `<head>` Synchronous Bootstrap**: Place `<meta name="color-scheme" content="light dark">` and a minimal synchronous inline `<script>` at the very top of `<head>`—**before** any `<link rel="stylesheet">` or `<body>`. Never overwrite the persisted `"system"` preference with the resolved `"light"` or `"dark"` value.
2. **Atomic Root Attribute Flip (Zero Transition Flicker)**: **Never** apply global `* { transition: background-color, color }` rules. Switching theme updates only `document.documentElement.dataset.theme` atomically so CSS custom properties snap in a single frame—preserving active `<input>` focus, scroll position, and causing `0` DOM rebuilds.
3. **Native Shell Zero-FOUC Specification**:
   - **macOS (`AppKit` / `WKWebView`)**: Set `NSWindow.backgroundColor` to the resolved canvas color (`#111316` Dark / `#FFFFFF` Light) before showing the window, and configure `WKWebView.setValue(false, forKey: "drawsBackground")` so the webview never flashes white before first paint.
   - **Windows (`WebView2`)**: Set `ICoreWebView2Controller2.DefaultBackgroundColor` synchronously during controller initialization to match the resolved theme canvas.
   - **Android (`WindowInsetsControllerCompat`)**: Synchronize system status bar and navigation bar icon contrast (`isAppearanceLightStatusBars` / `isAppearanceLightNavigationBars`) and window background immediately in `Activity.onCreate` before inflating content.

```html
<meta name="color-scheme" content="light dark">
<script>
  (function () {
    var mode = 'system';
    try {
      var saved = window.localStorage.getItem('flx.themeMode');
      if (saved === 'light' || saved === 'dark' || saved === 'system') mode = saved;
    } catch (e) {}
    var mq = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)');
    var resolved = mode === 'system' ? (mq && mq.matches ? 'dark' : 'light') : mode;
    var root = document.documentElement;
    root.setAttribute('data-theme-mode', mode);
    root.setAttribute('data-theme', resolved);
    root.style.colorScheme = resolved;
  })();
</script>
```

Short theme labels are standardized across all form factors:
- `zh-Hans`: `系统` / `浅色` / `深色` (default: `系统`)
- `en`: `System` / `Light` / `Dark` (default: `System`)

### 3.3 Color & Surface Matrix

Obsidian Dark is engineered on Linear-grade neutral obsidian planes—never a naive luminance inversion of Light mode.

| Role | CSS Token | Light Mode | Obsidian Dark Mode | Usage |
| :--- | :--- | :--- | :--- | :--- |
| Canvas | `--color-bg-canvas` | `#FFFFFF` | `#111316` | Primary stage canvas |
| Sidebar / Rail | `--color-bg-sidebar` | `#F7F8FA` | `#16181D` | Left icon rail & docked inspector |
| Subtle / Capsule | `--color-bg-subtle` | `#F2F3F5` | `#1C1F26` | Segmented track, neutral pills, hover rows |
| Elevated Surface | `--color-bg-elevated` | `#FFFFFF` | `#1C1F26` | Modals, popovers, TV panel base |
| Raised Surface | `--color-bg-raised` | `#ECEEF2` | `#272B35` | Segmented active thumb, TV focused tile |
| Hairline Border | `--color-border-hairline` | `rgba(0, 0, 0, 0.07)` | `rgba(255, 255, 255, 0.08)` | 1px dividers (dropped on TV) |
| Primary Text | `--color-text-primary` | `#111316` | `#F2F4F8` | Exit headline, primary labels |
| Secondary Text | `--color-text-secondary` | `#5E6470` | `#8C93A1` | Descriptions, metadata, tabs |
| Brand Accent | `--color-accent` | `#2F6FEB` | `#58A6FF` | Single brand accent & focus ring |
| Success | `--color-status-success` | `#15803D` | `#3FB950` | Connected indicator dot, verified hop |
| Danger | `--color-status-danger` | `#E5484D` | `#E5484D` | Critical errors, failed hops |
| Amber / AI Lease | `--color-status-amber` | `#D97706` | `#F59E0B` | Attention hints & active AI temporary lease |
| Light Control Shadow | `--shadow-control` | `0 1px 2px rgba(0, 0, 0, 0.04)` | `0 1px 2px rgba(0, 0, 0, 0.32)` | Minimal instrument grounding |

---

## 4. Global All-Language Typography, RTL & On-Demand Packs

`flx` is architected from Day 1 for **all world languages** without English-centric layout breakage.

### 4.1 Global System Font Fallback Stack
No external webfont CDNs. Native OS shaping ensures crisp diacritics, ligatures, CJK stroke balance, and bidirectional Arabic/Hebrew shaping offline:

```css
--font-sans:
  -apple-system, BlinkMacSystemFont, "SF Pro Text", "SF Pro Display",
  "PingFang SC", "PingFang TC", "Hiragino Sans", "Apple SD Gothic Neo",
  "Segoe UI", "Microsoft YaHei", "Yu Gothic UI", "Malgun Gothic",
  "Noto Sans Arabic", "Geeza Pro", "Arial Hebrew",
  "Noto Sans Devanagari", "Kohinoor Devanagari",
  "Thonburi", "Noto Sans Thai",
  "Noto Sans", system-ui, sans-serif;
```

- **Latin & Cyrillic**: SF Pro / Segoe UI / Noto Sans (including extended German compounds and Slavic diacritics).
- **CJK (zh-Hans, zh-Hant, ja, ko)**: PingFang SC/TC, Hiragino Sans, Apple SD Gothic Neo, Microsoft YaHei, Yu Gothic UI, Malgun Gothic.
- **RTL Scripts (ar, he, fa, ur)**: Geeza Pro, Noto Sans Arabic, Arial Hebrew — paired with native `dir="rtl"` and 100% CSS Logical Properties (`margin-inline-start`, `padding-inline-end`, `border-inline-start`, `inset-inline-end`, `text-align: start`).
- **Devanagari & Thai (hi, mr, th)**: Kohinoor Devanagari, Noto Sans Devanagari, Thonburi, Noto Sans Thai — with `line-height >= 1.45` to protect tall ascenders/vowel marks from clipping.
- **Monospace & Numerals**: `"SF Mono", ui-monospace, "JetBrains Mono", Menlo, Consolas, monospace` with mandatory `font-variant-numeric: tabular-nums` on every latency, speed, port, IP, and countdown.

### 4.2 Anti-Lost Searchable Language Popover & External On-Demand Packs
- **Zero native `<select>`**. Language selection uses a **searchable custom frosted-glass Popover** (`backdrop-filter: blur(16px)`).
- **Pinned First Option**: Item #1 is always **Follow System** with the detected system language shown in parentheses (e.g., `跟随系统（简体中文）` / `Follow System (English)`).
- **Anti-Lost Endonym Invariant**: Every language entry ALWAYS renders its **native endonym** (`简体中文`, `English`, `日本語`, `Deutsch`, `العربية`, `한국어`, `हिन्दी`, `ไทย`, `Українська`, etc.)—never translated into the active UI language—so users can always find their way back if they accidentally switch into an unfamiliar script.
- **Dual-Key Live Search**: Search matches native endonyms, English names, and BCP-47 tags simultaneously across the full compact global registry `[bcp47, native_endonym, english_name, dir]`.
- **On-Demand Pack Architecture**: Built-in live dictionaries (`zh-Hans`, `en`, `ja`, `de`, `ar`) operate offline with zero latency; external global packs load on demand along the deterministic fallback chain `requested-locale -> base-language -> system-fallback -> en`.

### 4.3 RTL Technical-Field Isolation & Logical CSS Gate
- **Technical Fields Never Reverse in RTL**: Every IP address, proxy port (`127.0.0.1:10809`), CIDR (`198.18.0.0/15`), domain/URL (`api.anthropic.com`), CLI command, and diagnostic path MUST declare `dir="ltr"` and CSS `unicode-bidi: isolate;`.
- **Static CSS Logical-Property Enforcement**: Physical properties (`margin-left`, `margin-right`, `padding-left`, `padding-right`, `border-left`, `border-right`, `left:`, `right:`) are forbidden in `design/**/*.css` unless explicitly justified inline with `/* physical-ok: <reason> */` (e.g., macOS physical window traffic-light inset).

### 4.4 Form Alignment & Overlay Scroll Chain
- Form labels enforce uniform `line-height: 1.4` and `min-height: 20px`; form grids apply `align-items: end` so mixed-script labels never skew control baselines.
- Modals and tall popovers enforce `max-height: min(82vh, 680px); display: flex; flex-direction: column;` with scrollable body `flex: 1 1 auto; min-height: 0; overflow-y: auto;`.

---

## 5. Two-Layer Token Architecture & Five Form Factors

Tokens live in `design/tokens/tokens.json` and `design/tokens/tokens.css`:
- **Layer 1 (Shared)**: Colors (Light & Obsidian Dark), global typography, radii, 1.5px icon geometry, `150ms` motion curve.
- **Layer 2 (Form-Factor Mapping)**:

| Form Factor | Target Viewport | Key Structural Rules |
| :--- | :--- | :--- |
| `desktop` | `1440x900` | Exact `68px` left icon rail (`8+52+8` macOS traffic-light alignment), calm 3:1 main stage (`28–36px` headline), docked `360px` collapsible right inspector (`Cmd+\`), never a canvas-blocking overlay drawer. |
| `mobile` | `390x844` | Single-hand ergonomics, touch targets `>= 44x44px`, inputs `>= 16px` (prevents iOS Safari auto-zoom), `env(safe-area-inset-*)`. |
| `tv` | `1920x1080` | **Zero 1px hairlines** (`border-width: 0`); tonal elevation only (`#111316 -> #1C1F26 -> #272B35`); 5% overscan padding (`>= 48px` block, `>= 64px` inline); body `>= 24px`, heading `32–40px`, icons `28/32/36px`, gap `>= 24px`; `3px` accent focus ring (`outline-offset: 2px`) + full D-pad keyboard navigation. |
| `router-compact` | `800x640` | Under `max-width: 900px`, left rail collapses to `48px` compact top bar; core canvas net width `>= 520px`; zero horizontal overflow. |
| `extension` | `360x520` | Single-column high-density popup; zero sidebar or ornament; power toggle, mode capsule, current tab exit node, latency, and AI lease indicator only. |

---

## 6. Kernel Dual-Layer Envelope & Triplet i18n Contract

The `flx` kernel emits diagnostic and governance events using a **Dual-Layer Envelope** (Machine-Stable Layer + Human Presentation Layer) whose human fields carry **Triplets** (`{ key, params, localized }`):

```json
{
  "code": "route.verified",
  "facts": {
    "host": "api.anthropic.com",
    "exit_iso": "JP",
    "exit_city": "Tokyo",
    "rtt_ms": 38,
    "protocol": "VLESS"
  },
  "active_locale": "zh-Hans",
  "message": {
    "key": "diag.verdict.ok",
    "params": { "host": "api.anthropic.com", "node": "JP Tokyo", "rtt": 38 },
    "localized": "已通过 JP Tokyo 稳定直达 api.anthropic.com（38 ms）"
  },
  "next_action": {
    "key": "diag.action.healthy",
    "params": {},
    "localized": "链路健康，无需干预"
  }
}
```

### Frontend Rendering Invariant
1. Machine logic (`status` coloring, sorting, port binding, telemetry badges) reads ONLY the machine-stable layer (`code`, `facts`).
2. Visible human text renders the kernel's `localized` field verbatim whenever `active_locale` matches the UI locale—**the frontend NEVER overwrites backend localized text with hardcoded English strings**.
3. If `active_locale` differs (e.g., user switches UI language on cached payloads), the client resolves `{ key, params }` via the active language pack and fallback chain.

---

## 7. Automated Verification Gates

Run `node design/scripts/verify-ui-gates.mjs` (zero external dependencies; uses local Headless Chrome via CDP) to verify all 6 gates:

1. **Gate 1 — Zero Emoji Scan**: `design/` and `docs/design/` contain `0` pictographic or flag emoji.
2. **Gate 2 — ES2017 Syntax Gate**: `design/**/*.js` contains `0` uses of `??` or `?.`.
3. **Gate 3 — Multi-Form-Factor & Multi-Language Overflow + Tri-State Theme Gate**: Verifies `scrollWidth === clientWidth` across all 5 form factors in `zh-Hans`, `en`, `de` (long German words), and `ar` (`dir === "rtl"`), zero native `<select>`, Mobile ergonomics, TV zero-hairline + `3px` D-pad focus ring, and `System / Light / Dark` computed theme colors.
4. **Gate 4 — Behavioral Render-Level i18n Probe**: Injects live Dual-Layer Kernel Envelopes (`code`/`facts` + `active_locale` + triplet `message`/`next_action`) and asserts `0` CJK characters in `en` and verbatim backend Chinese rendering in `zh-Hans` with zero English sentence leakage.
5. **Gate 5 — Three-Layer Zero-Flicker Gate**:
   - `MutationObserver`: Two consecutive equivalent state frames produce `0` DOM mutations.
   - Quiescent state: `0` running animations (`animationName === "none"` on every element, `0` `infinite` CSS rules).
   - 3-Second Idle Pixel Diff: `0.0000%` pixel difference across Light, Dark, and System modes.
6. **Gate 6 — Headless Screenshot Evidence**: Saves visual verification screenshots in `design/evidence/` (total `< 1.5 MB`), including both active AI lease and zero-lease empty-state subtraction views.
