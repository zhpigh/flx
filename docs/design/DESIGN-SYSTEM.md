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
- **One restrained cold accent per theme**: Studio Light (`#2F6FEB`), Linear Obsidian (`#58A6FF`), Midnight Slate (`#60A5FA`), Warm Paper (`#2459C8`), High-Contrast (`#7CC4FF`).
- **Strictly forbidden**: rainbow gradients, neon glows, generic AI purple-pink gradients.
- **One high-contrast primary CTA per screen** with WCAG AA/AAA foreground-on-accent contrast (`>= 4.5:1`). Latency, protocol (`VLESS`, `Hysteria2`, `WireGuard`), counts, and quality metadata use quiet neutral capsules (`--color-bg-subtle`).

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

## 3. Native Six-Theme System (`System / Light / Dark / Midnight / Warm Paper / High Contrast`) & Zero-FOUC Contract

### 3.1 Six-Theme Modes (Single Source of Truth)
All themes are derived from a single token source (`design/tokens/tokens.json` -> `design/tokens/tokens.css`), strictly preserving architectural restraint, a single cold accent per theme, zero neon gradients, and automated WCAG AA/AAA mathematical verification:

1. **`system` (default)**: Follows OS `prefers-color-scheme` live (`light` or `dark`) via `matchMedia`. Persisted storage **never** overwrites `"system"` with the resolved theme.
2. **`light` (Studio Light)**: Crisp architectural daylight (`#FFFFFF` canvas, `#F7F8FA` sidebar, `#2F6FEB` accent).
3. **`dark` (Linear Obsidian)**: Neutral low-glare obsidian (`#111316` canvas, `#16181D` sidebar, `#1C1F26` elevated, `#58A6FF` accent).
4. **`midnight` (Midnight Slate)**: Deep oceanic slate blue crafted for extended night engineering sessions (`#0B101B` canvas, `#101726` sidebar, `#162033` elevated, `#1F2D45` raised, `#60A5FA` accent, `rgba(255,255,255,0.09)` hairlines).
5. **`warm-paper` (Warm Alabaster)**: Eye-friendly low-glare reading parchment without harsh pure white (`#F7F4EE` canvas, `#EFEAE0` sidebar, `#E7E1D5` elevated, `#2459C8` accent, `rgba(24,20,14,0.09)` hairlines).
6. **`high-contrast` (High-Contrast)**: Accessibility ultra-contrast professional theme (`#000000` canvas, `#0A0D12` sidebar, `#141922` elevated, `#7CC4FF` accent, `>= 12:1` primary text, `>= 7:1` secondary & muted text, crisp `2px` borders and focus rings).

Switching between any of the 6 themes persists immediately with zero "Save" button.

### 3.2 First-Paint Zero-FOUC Inline Contract & Atomic Theme Switching
To guarantee **0ms FOUC (zero white flash)** across all 6 theme modes:

1. **Web / WebView `<head>` Synchronous Bootstrap**: Place `<meta name="color-scheme" content="light dark">` and a minimal synchronous inline `<script>` at the very top of `<head>`—**before** any `<link rel="stylesheet">` or `<body>`. Validate all 6 legal theme IDs (`system`, `light`, `dark`, `midnight`, `warm-paper`, `high-contrast`), map resolved `light` / `warm-paper` to `colorScheme = 'light'` and `dark` / `midnight` / `high-contrast` to `colorScheme = 'dark'`, and never overwrite `"system"` in persistence.
2. **Atomic Root Attribute Flip (Zero Transition Flicker)**: **Never** apply global `* { transition: background-color, color }` rules. Switching theme updates only `document.documentElement` attributes atomically so CSS custom properties snap in a single frame—preserving active `<input>` focus, scroll position, and causing `0` DOM rebuilds.
3. **Native Shell Zero-FOUC Specification**:
   - **macOS (`AppKit` / `WKWebView`)**: Set `NSWindow.backgroundColor` to the resolved theme canvas color (`#FFFFFF`, `#111316`, `#0B101B`, `#F7F4EE`, or `#000000`) before showing the window, and configure `WKWebView.setValue(false, forKey: "drawsBackground")` so the webview never flashes white before first paint.
   - **Windows (`WebView2`)**: Set `ICoreWebView2Controller2.DefaultBackgroundColor` synchronously during controller initialization to match the resolved theme canvas.
   - **Android (`WindowInsetsControllerCompat`)**: Synchronize system status bar and navigation bar icon contrast (`isAppearanceLightStatusBars` / `isAppearanceLightNavigationBars` = `true` for `light`/`warm-paper`, `false` for `dark`/`midnight`/`high-contrast`) and window background immediately in `Activity.onCreate` before inflating content.

```html
<meta name="color-scheme" content="light dark">
<script>
  (function () {
    var VALID = { system: 1, light: 1, dark: 1, midnight: 1, 'warm-paper': 1, 'high-contrast': 1 };
    var mode = 'system';
    try {
      var saved = window.localStorage.getItem('flx.themeMode');
      if (saved && VALID[saved]) mode = saved;
    } catch (e) {}
    var mq = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)');
    var resolved = mode === 'system' ? (mq && mq.matches ? 'dark' : 'light') : mode;
    var scheme = (resolved === 'light' || resolved === 'warm-paper') ? 'light' : 'dark';
    var root = document.documentElement;
    root.setAttribute('data-theme-mode', mode);
    root.setAttribute('data-theme', resolved);
    root.style.colorScheme = scheme;
  })();
</script>
```

Short theme labels are standardized across all form factors:
- `zh-Hans`: `系统` / `浅色` / `深色` / `深海蓝` / `暖纸` / `高对比`
- `en`: `System` / `Light` / `Dark` / `Midnight` / `Warm Paper` / `High Contrast`

### 3.3 Color & Surface Matrix (WCAG AA/AAA Verified)

Every solid theme is independently tuned—never naive luminance inversion. Gate 7 mathematically asserts `text-primary >= 7.0:1` (`>= 12.0:1` in High-Contrast), `text-secondary >= 4.5:1` (`>= 7.0:1` in High-Contrast), `text-muted >= 4.5:1` (`>= 7.0:1` in High-Contrast) on both canvas and sidebar surfaces, and primary button foreground-on-accent `>= 4.5:1`.

| Role | CSS Token | Studio Light | Linear Obsidian | Midnight Slate | Warm Paper | High-Contrast |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Canvas | `--color-bg-canvas` | `#FFFFFF` | `#111316` | `#0B101B` | `#F7F4EE` | `#000000` |
| Sidebar / Rail | `--color-bg-sidebar` | `#F7F8FA` | `#16181D` | `#101726` | `#EFEAE0` | `#0A0D12` |
| Subtle / Capsule | `--color-bg-subtle` | `#F2F3F5` | `#1C1F26` | `#162033` | `#ECE6DA` | `#141922` |
| Elevated Surface | `--color-bg-elevated` | `#FFFFFF` (TV `#EEF1F6`) | `#1C1F26` | `#162033` | `#E7E1D5` | `#141922` |
| Raised Surface | `--color-bg-raised` | `#ECEEF2` (TV `#DFE5F0`) | `#272B35` | `#1F2D45` | `#DDD5C6` (TV `#D9D0BE`) | `#222A38` |
| Hairline Border | `--color-border-hairline` | `rgba(0,0,0,0.07)` | `rgba(255,255,255,0.08)` | `rgba(255,255,255,0.09)` | `rgba(24,20,14,0.09)` | `rgba(255,255,255,0.34)` |
| Primary Text | `--color-text-primary` | `#111316` | `#F2F4F8` | `#ECF2FF` | `#1B1814` | `#FFFFFF` |
| Secondary Text | `--color-text-secondary` | `#4B515E` | `#9FA7B5` | `#A8B7D1` | `#4F483E` | `#D8E1EE` |
| Muted Text | `--color-text-muted` | `#626876` | `#838B9A` | `#8698B8` | `#615A4F` | `#B4C2D6` |
| Brand Accent | `--color-accent` | `#2F6FEB` | `#58A6FF` | `#60A5FA` | `#2459C8` | `#7CC4FF` |
| Accent Contrast | `--color-accent-contrast` | `#FFFFFF` | `#0C1118` | `#08101D` | `#FFFFFF` | `#000000` |
| Success | `--color-status-success` | `#15803D` | `#3FB950` | `#4ADE80` | `#166534` | `#5CE67A` |
| Danger | `--color-status-danger` | `#C93137` | `#F87171` | `#F87171` | `#B91C1C` | `#FF7B82` |
| Amber / AI Lease | `--color-status-amber` | `#B45309` | `#F59E0B` | `#FBBF24` | `#9A4E04` | `#FFD15C` |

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

Run `node design/scripts/verify-ui-gates.mjs` (zero external dependencies; uses local Headless Chrome via CDP) to verify all 7 gates:

1. **Gate 1 — Zero Emoji Scan**: `design/` and `docs/design/` contain `0` pictographic or flag emoji.
2. **Gate 2 — ES2017 Syntax Gate (JS + HTML Inline `<script>`)**: `design/**/*.js` and inline `<script>` blocks in `design/**/*.html` contain `0` uses of `??` or `?.`; `design/**/*.css` enforces 100% logical properties, zero `infinite` animations, and zero global `*` theme transitions.
3. **Gate 3 — Multi-Form-Factor & Multi-Language Overflow + 6-Theme Atomic Gate**: Verifies `scrollWidth === clientWidth` across all 5 form factors in `zh-Hans`, `en`, `de` (long German words), and `ar` (`dir === "rtl"`), zero native `<select>`, Mobile ergonomics, TV zero-hairline + `3px` D-pad focus ring + Light/Warm-Paper 3-meter tonal surface elevation distinction, and atomic 6-theme switching (`system` dark/light, `light`, `dark`, `midnight`, `warm-paper`, `high-contrast`) preserving focus, scroll, and zero DOM rebuilds.
4. **Gate 4 — Behavioral Render-Level i18n Probe**: Injects live Dual-Layer Kernel Envelopes (`code`/`facts` + `active_locale` + triplet `message`/`next_action`) and asserts `0` CJK characters in `en` and verbatim backend Chinese rendering in `zh-Hans` with zero English sentence leakage.
5. **Gate 5 — Three-Layer Zero-Flicker Gate**:
   - `MutationObserver`: Two consecutive equivalent state frames produce `0` DOM mutations.
   - Quiescent state: `0` running animations (`animationName === "none"` on every element, `0` `infinite` CSS rules).
   - 3-Second Idle Pixel Diff: `0.0000%` pixel difference across all 5 solid themes (`dark`, `light`, `midnight`, `warm-paper`, `high-contrast`).
6. **Gate 6 — Headless Screenshot Evidence**: Saves visual verification screenshots in `design/evidence/` (total `< 1.5 MB`), covering all 5 form factors, active/empty AI lease states, RTL language popover, and `midnight`, `warm-paper`, and `high-contrast` themes.
7. **Gate 7 — WCAG Mathematical Contrast Gate**: Parses `design/tokens/tokens.json` directly and mathematically computes relative luminance and contrast ratios for all 5 solid themes (`light`, `dark`, `midnight`, `warm-paper`, `high-contrast`), hard-asserting primary text `>= 7.0:1` (`>= 12.0:1` in High-Contrast), secondary & muted text `>= 4.5:1` (`>= 7.0:1` in High-Contrast) on canvas and sidebar surfaces, and primary button foreground-on-accent `>= 4.5:1`.
