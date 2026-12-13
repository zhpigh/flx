# ADR-0003: Single-Source Global i18n, External Packs & Three-Layer Gate

- **Status**: Accepted
- **Date**: 2026-12-14

## Context

`flx` targets global users from Day 1 (including LTR and RTL scripts) while keeping the release binary under 12 MB and avoiding mixed-language errors, broken printf-style placeholders (`%s`/`%1$s`), or brittle natural-language assertions in backend tests.

## Decision

1. **Compact Global Locale Registry**: Embed a compact static registry (~190+ ISO 639-1 and regional BCP-47 entries, a few KB) in `flx-i18n` with 4-tuple metadata (`bcp47_code`, `native_endonym`, `english_name`, `dir: Ltr | Rtl`) and **explicit** multi-level fallback chains (never naive hyphen truncation): `zh-TW`/`zh-HK`/`zh-MO` -> `zh-Hant` -> `en` (never `zh-Hans`), `zh-CN`/`zh-SG` -> `zh-Hans` -> `en`, `ar-SA` -> `ar` -> `en`, `pt-BR` -> `pt` -> `en`, `es-MX` -> `es` -> `en`.
2. **Embedded Core + External JSON Hot-Loader**: Compile `locales/en.json` and `locales/zh-Hans.json` into the binary via `include_str!` (< 70 KB total), and provide a runtime external JSON locale pack loader (`LocaleCatalog::load_external_dir` / `load_pack_json`) that validates placeholders, rejects empty strings / `%s` formats, and resolves missing keys along the locale's fallback chain.
3. **Named Placeholders Only**: Standardize on `{name}` placeholders; forbid `%s`, `%1$s`, etc.
4. **Two-Layer Response Envelope**: Emit a machine-stable layer (`ok`, `code`, `step_id`, `retryable`, `facts`, `active_locale`, `message_key`, `params`) alongside a localized human presentation layer (`message`, `next_action`, plus separate redacted `diagnostic`). Business/protocol/safety tests assert ONLY `code` and `facts`, never natural-language copy.
5. **Three-Layer Automated Gate**:
   - **Layer 1 (Static Parity)**: Zero symmetric difference between `en.json` and `zh-Hans.json`, zero empty strings, 100% `MessageKey::ALL` coverage, identical `{placeholder}` sets, zero printf placeholders.
   - **Layer 2 (Exhaustive Enum Sweep)**: Iterate every status, diagnostic step, error code, and audit action in `en` (0 CJK chars) and `zh-Hans` (contains Chinese, zero untranslated English sentences).
   - **Layer 3 (External Pack + RTL Integration)**: Verify runtime hot-loading of external `de` and RTL `ar` packs with fallback-chain resolution and RTL direction metadata.

## Consequences

- Global language support ships from Day 1 with negligible binary footprint.
- Adding or altering any key without updating both embedded dictionaries fails `just check` immediately.
- Downstream tests stay resilient to copy refinements.
