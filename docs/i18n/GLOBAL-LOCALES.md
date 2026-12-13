# flx Global Locales Architecture & Contribution Guide

`flx` supports **200 global languages and regional BCP-47 locales** from Day 1 (including LTR and RTL scripts) without bloating the single-core Rust binary. This document describes the three-tier anti-bloat packaging architecture, explicit BCP-47 fallback chains, quality redlines, and how to use `scripts/sync-locales.py` to validate or contribute locale packs.

See also [ADR-0003: Single-Source Global i18n, External Packs & Three-Layer Gate](../adr/0003-i18n-single-source-and-three-layer-gate.md).

---

## 1. Three-Tier Anti-Bloat Architecture

Bundling hundreds of full dictionaries and CLDR formatting tables into a core daemon binary wastes megabytes of disk and memory. Instead, `flx` splits global localization into three tiers plus zero-byte system formatting:

| Tier | Manifest `tier` | Scope | Storage & Loading | Footprint Budget |
| --- | --- | --- | --- | --- |
| **Tier 1: Built-in Core** | `builtin` | `en`, `zh-Hans` + 200-locale static metadata index (`GLOBAL_LOCALE_REGISTRY`) | Compiled into `flx-i18n` via `include_str!` (`locales/en.json`, `locales/zh-Hans.json`) | `< 70 KB` raw embedded (~7.6 KB raw / ~3.3 KB gzip today) |
| **Tier 2: Pre-translated Global Packs** | `external_pack` | 24 major world languages (covering 95%+ of global population, incl. 4 RTL scripts) | Shipped as standalone UTF-8 JSON files under `locales/<bcp47>.json`; hot-loaded at runtime via `LocaleCatalog::load_external_dir` / `load_pack_json` | `< 5 KB` gzip per pack (max today: `2,203 B` for `th.json`) |
| **Tier 3: On-Demand / AI-Generated** | `on_demand` | 174 additional ISO 639-1 & regional locales indexed in `locales/manifest.json` | Not pre-bundled; scaffolded via `scripts/sync-locales.py --scaffold <bcp47>` for community contributions or generated on demand by a local/cloud AI model into an external pack folder | `0 B` in core binary; `locales/manifest.json` `< 10 KB` gzip (`4,669 B` today) |
| **Zero-Byte System `Intl`** | — | Dates, times, numbers, plural/unit formatting, collation | Delegated directly to host OS / runtime APIs (`Intl.DateTimeFormat`, `Intl.NumberFormat`, Apple `Foundation.Locale`, POSIX locale) — zero bundled CLDR tables | `0 B` |

### Key Design Properties

- **Single Source of Truth**: `locales/en.json` defines the canonical key set (currently 46 keys) and every `{placeholder}` variable name. `crates/flx-i18n/src/keys.rs` (`MessageKey::ALL`) enforces 100% compile-time parity with `locales/en.json` and `locales/zh-Hans.json`.
- **Native Endonyms Only**: Every entry in `locales/manifest.json` and `GLOBAL_LOCALE_REGISTRY` stores its native `endonym` (e.g., `日本語`, `العربية`, `繁體中文`, `Español`). Language switchers must always display the native endonym verbatim and never translate language names into the active UI language.
- **Partial External Pack Tolerance**: At runtime, `LocaleCatalog::render` resolves translations **per key** along the explicit fallback chain, so even a partially translated Tier-3 external pack degrades gracefully key-by-key to its parent locale and ultimately `en`.

---

## 2. Shipped Tier-1 & Tier-2 Packs (26 Languages)

| # | BCP-47 | Native Endonym | English Name | Direction | Tier | File |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | `en` | English | English | `ltr` | `builtin` | `locales/en.json` |
| 2 | `zh-Hans` | 简体中文 | Chinese (Simplified) | `ltr` | `builtin` | `locales/zh-Hans.json` |
| 3 | `zh-Hant` | 繁體中文 | Chinese (Traditional) | `ltr` | `external_pack` | `locales/zh-Hant.json` |
| 4 | `ja` | 日本語 | Japanese | `ltr` | `external_pack` | `locales/ja.json` |
| 5 | `ko` | 한국어 | Korean | `ltr` | `external_pack` | `locales/ko.json` |
| 6 | `es` | Español | Spanish | `ltr` | `external_pack` | `locales/es.json` |
| 7 | `fr` | Français | French | `ltr` | `external_pack` | `locales/fr.json` |
| 8 | `de` | Deutsch | German | `ltr` | `external_pack` | `locales/de.json` |
| 9 | `pt-BR` | Português (Brasil) | Portuguese (Brazil) | `ltr` | `external_pack` | `locales/pt-BR.json` |
| 10 | `ru` | Русский | Russian | `ltr` | `external_pack` | `locales/ru.json` |
| 11 | `ar` | العربية | Arabic | `rtl` | `external_pack` | `locales/ar.json` |
| 12 | `hi` | हिन्दी | Hindi | `ltr` | `external_pack` | `locales/hi.json` |
| 13 | `id` | Bahasa Indonesia | Indonesian | `ltr` | `external_pack` | `locales/id.json` |
| 14 | `vi` | Tiếng Việt | Vietnamese | `ltr` | `external_pack` | `locales/vi.json` |
| 15 | `th` | ไทย | Thai | `ltr` | `external_pack` | `locales/th.json` |
| 16 | `tr` | Türkçe | Turkish | `ltr` | `external_pack` | `locales/tr.json` |
| 17 | `it` | Italiano | Italian | `ltr` | `external_pack` | `locales/it.json` |
| 18 | `nl` | Nederlands | Dutch | `ltr` | `external_pack` | `locales/nl.json` |
| 19 | `pl` | Polski | Polish | `ltr` | `external_pack` | `locales/pl.json` |
| 20 | `uk` | Українська | Ukrainian | `ltr` | `external_pack` | `locales/uk.json` |
| 21 | `he` | עברית | Hebrew | `rtl` | `external_pack` | `locales/he.json` |
| 22 | `fa` | فارسی | Persian | `rtl` | `external_pack` | `locales/fa.json` |
| 23 | `ms` | Bahasa Melayu | Malay | `ltr` | `external_pack` | `locales/ms.json` |
| 24 | `sv` | Svenska | Swedish | `ltr` | `external_pack` | `locales/sv.json` |
| 25 | `bn` | বাংলা | Bengali | `ltr` | `external_pack` | `locales/bn.json` |
| 26 | `ur` | اردو | Urdu | `rtl` | `external_pack` | `locales/ur.json` |

---

## 3. Explicit BCP-47 Fallback Chains & RTL Metadata

`flx` **never** uses naive hyphen truncation (which would corrupt `zh-TW` → `zh` → `zh-Hans`). Both `crates/flx-i18n/src/registry.rs::fallback_chain` and `locales/manifest.json` enforce explicit multi-level fallback chains:

- **Traditional Chinese** (NEVER falls back to `zh-Hans`):
  - `zh-TW` → `["zh-Hant", "en"]`
  - `zh-HK` → `["zh-Hant", "en"]`
  - `zh-MO` → `["zh-Hant", "en"]`
  - `zh-Hant` → `["en"]`
- **Simplified Chinese**:
  - `zh-CN` (canonicalized to `zh-Hans`) → `["en"]`
  - `zh-SG` → `["zh-Hans", "en"]`
- **Regional Variants**:
  - `pt-BR`, `pt-PT` → `["pt", "en"]`
  - `es-MX`, `es-419` → `["es", "en"]`
  - `ar-SA`, `ar-EG` → `["ar", "en"]`
  - `de-AT`, `de-CH` → `["de", "en"]`
  - `fr-CA` → `["fr", "en"]`
  - `nb`, `nn` → `["no", "en"]`
- **Default**: All other primary language tags fall back directly to `["en"]`.

### RTL Directionality

All 13 right-to-left entries in `locales/manifest.json` (`ae`, `ar`, `ar-EG`, `ar-SA`, `dv`, `fa`, `he`, `ks`, `ps`, `sd`, `ug`, `ur`, `yi`) carry `"dir": "rtl"`. `ResponseEnvelope` propagates `direction: "rtl"` so CLI, desktop, and web surfaces can mirror layout automatically.

---

## 4. Translation Quality Rules

Every Tier-1 and Tier-2 pack under `locales/` must satisfy these hard invariants:

1. **Exact Key Parity**: Symmetric difference with `locales/en.json` is strictly `0` (no missing or unknown keys).
2. **Named Placeholders Only**: Keep every `{placeholder}` identifier (such as `{mode}`, `{outbound}`, `{tx_id}`, `{remaining_ms}`) verbatim in ASCII. Never translate placeholder variable names and never use printf-style placeholders (`%s`, `%d`, `%1$s`).
3. **Preserve Brand & Technical Tokens**: Keep `flx`, `flxctl daemon`, `flxctl audit`, `MCP`, `DNS`, `TUN`, `Fake-IP`, `HTTP`, `SOCKS5`, `CLI`, `URL`, `AI`, `UUID`, and literal theme tokens (`system`, `light`, `dark`) untranslated where they refer to commands or protocol identifiers.
4. **Native Localization**: Translate all natural-language prose idiomatically; copying English sentences (> 2 non-technical words) verbatim fails the gate.
5. **Script & Leakage Hygiene**:
   - Non-Latin script packs (`zh-Hans`, `zh-Hant`, `ja`, `ko`, `ru`, `uk`, `ar`, `he`, `fa`, `ur`, `hi`, `bn`, `th`) must contain target Unicode script characters in every entry.
   - Non-CJK packs must contain **0 CJK ideographs or fullwidth CJK punctuation**.
   - All packs must contain **0 cartoon or country-flag Emoji**.
6. **Compact Size**: Each locale pack must compress to `< 5 KB` with gzip level 9; `locales/manifest.json` must compress to `< 10 KB`.

---

## 5. Using `scripts/sync-locales.py`

`scripts/sync-locales.py` uses only the Python 3 standard library and completes full repository validation in ~20 ms.

### Validate All Packs & Manifest (`--check`)

```bash
python3 scripts/sync-locales.py --check
# or simply (default mode is --check):
python3 scripts/sync-locales.py
```

Checks enforced:
1. Key symmetric difference against `locales/en.json` is empty.
2. Zero empty values, zero `TODO(...)` scaffold remnants, zero `%s`/`%1$s`, 100% exact `{placeholder}` set parity.
3. No untranslated English copy-paste on non-English long sentences (> 2 non-technical words).
4. Mandatory target Unicode script characters for all 13 non-Latin script locales.
5. Zero CJK character leakage in all non-CJK packs.
6. Zero cartoon/flag Emoji across all packs.
7. `locales/manifest.json` integrity (`>= 200` locales, Rust `registry_data.rs` parity, explicit `zh-TW`/`zh-HK`/`zh-MO` → `zh-Hant` fallback, RTL `dir == "rtl"`, every `builtin`/`external_pack` file exists, per-pack gzip `< 5 KB`, manifest gzip `< 10 KB`).
8. Prints a compact report with locale count, pack count, key count, max gzip size, and elapsed milliseconds.

### Run Negative Mutation Self-Test (`--selftest`)

```bash
python3 scripts/sync-locales.py --selftest
```

Copies `locales/` into isolated temporary directories and injects 7 deliberate violations, asserting that `--check` exits non-zero for every single one:
1. Missing key in a pack (`de.json`)
2. Translated placeholder name (`{mode}` → `{modus}`)
3. Forbidden printf placeholder (`%s`)
4. Untranslated English copy-paste in a non-English pack (`fr.json`)
5. CJK character leaked into a non-CJK pack (`es.json`)
6. Cartoon Emoji (`🚀`) injected into a pack (`ja.json`)
7. Broken Traditional Chinese fallback (`zh-TW` → `["zh-Hans", "en"]`)

### Scaffold a New On-Demand Locale (`--scaffold <bcp47>`)

```bash
# Preview skeleton on stdout
python3 scripts/sync-locales.py --scaffold el

# Write skeleton directly to a file
python3 scripts/sync-locales.py --scaffold el --output locales/el.json
```

---

## 6. Contributing a New Locale Pack

1. **Check the BCP-47 tag** in `locales/manifest.json` (200 locales are already registered with verified `endonym`, `dir`, and `fallback`).
2. **Generate a skeleton**:
   ```bash
   python3 scripts/sync-locales.py --scaffold <bcp47> --output locales/<bcp47>.json
   ```
3. **Translate every entry**:
   - Replace every `TODO(<bcp47>): ...` string with natural, idiomatic copy in the target language.
   - Keep all `{placeholder}` variable names and CLI commands (`flxctl daemon`, `flxctl audit`) untouched.
   - If you are generating a Tier-3 pack locally with an AI assistant, pass the skeleton JSON and the rules in Section 4, then run `--check` against the generated file before loading it with `flx`.
4. **Promote to Tier-2 (for upstream PRs)**:
   - Update that locale's entry in `locales/manifest.json`: set `"tier": "external_pack"` and `"pack_file": "locales/<bcp47>.json"`.
   - If the language uses a non-Latin script not yet in `NON_LATIN_SCRIPT_REGEXES`, add its Unicode script range to `scripts/sync-locales.py`.
5. **Run the verification gates**:
   ```bash
   python3 scripts/sync-locales.py --check
   python3 scripts/sync-locales.py --selftest
   ```
6. Open a PR on `zhpigh/flx` with both checks passing.
