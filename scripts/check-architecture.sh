#!/usr/bin/env bash
set -euo pipefail

# Architecture DAG & Rust source file line-cap guard for flx (9-crate strict one-way DAG).
# Usage:
#   bash scripts/check-architecture.sh           # verify current workspace
#   bash scripts/check-architecture.sh --selftest # verify guard catches violations

MAX_LINES=400

run_check() {
    local metadata_json="$1"
    local crates_dir="$2"
    local max_lines="$3"
    local root_cargo_toml="${4:-Cargo.toml}"

    python3 - "$metadata_json" "$crates_dir" "$max_lines" "$root_cargo_toml" <<'PY'
import json
import sys
import tomllib
from pathlib import Path

metadata_raw = sys.argv[1]
crates_dir = Path(sys.argv[2])
max_lines = int(sys.argv[3])
root_cargo_toml = Path(sys.argv[4])

ALLOWED_DAG = {
    "flx-i18n": set(),
    "flx-core": {"flx-i18n"},
    "flx-proto": {"flx-core", "flx-i18n"},
    "flx-mesh": {"flx-core", "flx-proto", "flx-i18n"},
    "flx-capture": {"flx-core", "flx-proto", "flx-i18n"},
    "flx-heal": {"flx-core", "flx-proto", "flx-mesh", "flx-capture", "flx-i18n"},
    "flx-daemon": {"flx-core", "flx-proto", "flx-mesh", "flx-capture", "flx-heal", "flx-i18n"},
    "flx-cli": {"flx-daemon", "flx-core", "flx-proto", "flx-mesh", "flx-capture", "flx-heal", "flx-i18n"},
    "flx-ffi": {"flx-daemon", "flx-core", "flx-proto", "flx-mesh", "flx-capture", "flx-heal", "flx-i18n"},
}

meta = json.loads(metadata_raw)
workspace_members = set(meta.get("workspace_members", []))
packages = [p for p in meta.get("packages", []) if p.get("id") in workspace_members]
workspace_names = {p["name"] for p in packages}

errors = []

# 1. Verify strict one-way 9-crate DAG (no crate may reverse-depend on flx-ffi or higher layers)
for pkg in packages:
    name = pkg["name"]
    if name not in ALLOWED_DAG:
        errors.append(f"Unexpected workspace crate '{name}' not declared in ALLOWED_DAG")
        continue
    allowed = ALLOWED_DAG[name]
    for dep in pkg.get("dependencies", []):
        dep_name = dep["name"]
        if dep_name in workspace_names and dep_name not in allowed:
            errors.append(
                f"DAG violation: '{name}' depends on workspace crate '{dep_name}' "
                f"(allowed: {sorted(allowed)})"
            )

# 2. Verify <= MAX_LINES per non-generated .rs file
checked_files = 0
max_seen = 0
max_seen_file = ""
if crates_dir.exists():
    for rs_file in sorted(crates_dir.rglob("*.rs")):
        if "target" in rs_file.parts or "generated" in rs_file.parts:
            continue
        checked_files += 1
        with rs_file.open("r", encoding="utf-8") as fh:
            line_count = sum(1 for _ in fh)
        if line_count > max_seen:
            max_seen = line_count
            max_seen_file = str(rs_file)
        if line_count > max_lines:
            errors.append(
                f"Line-cap violation: {rs_file} has {line_count} lines (max {max_lines})"
            )

# 3. RSI #05 / L-016: Guard root Cargo.toml `[profile.release]` against `panic = "abort"`
#    using Python stdlib `tomllib` (catches section tables, dotted-key `profile.release.panic`,
#    and inline tables) so `flx-ffi` `extern "C"` `catch_unwind` stays effective in Release.
if root_cargo_toml.exists():
    try:
        cargo_data = tomllib.loads(root_cargo_toml.read_text(encoding="utf-8"))
    except tomllib.TOMLDecodeError as exc:
        errors.append(f"Failed to parse {root_cargo_toml} with tomllib: {exc}")
    else:
        release_panic = cargo_data.get("profile", {}).get("release", {}).get("panic")
        if release_panic == "abort":
            errors.append(
                f"RSI #05 / L-016 violation: {root_cargo_toml} sets `profile.release.panic = \"abort\"` "
                f"(breaks `flx-ffi` `catch_unwind`; use `[profile.release-cli]` for lean CLI binaries)"
            )
else:
    errors.append(f"Missing root Cargo.toml at {root_cargo_toml}")

if errors:
    for err in errors:
        print(f"FAIL: {err}", file=sys.stderr)
    sys.exit(1)

print(
    f"PASS architecture check ({len(packages)} workspace crates 9-crate DAG verified, "
    f"{checked_files} Rust files <= {max_lines} lines, max={max_seen} in {max_seen_file})"
)
PY
}

run_selftest() {
    local tmpdir
    tmpdir="$(mktemp -d)"
    trap 'rm -rf "${SELFTEST_TMPDIR:-}"' EXIT
    SELFTEST_TMPDIR="$tmpdir"

    # Valid 9-crate fixture
    local valid_meta='{
      "workspace_members": ["id-i18n", "id-core", "id-proto", "id-mesh", "id-capture", "id-heal", "id-daemon", "id-cli", "id-ffi"],
      "packages": [
        {"id": "id-i18n", "name": "flx-i18n", "dependencies": []},
        {"id": "id-core", "name": "flx-core", "dependencies": [{"name": "flx-i18n"}]},
        {"id": "id-proto", "name": "flx-proto", "dependencies": [{"name": "flx-core"}, {"name": "flx-i18n"}]},
        {"id": "id-mesh", "name": "flx-mesh", "dependencies": [{"name": "flx-core"}, {"name": "flx-proto"}, {"name": "flx-i18n"}]},
        {"id": "id-capture", "name": "flx-capture", "dependencies": [{"name": "flx-core"}, {"name": "flx-proto"}, {"name": "flx-i18n"}]},
        {"id": "id-heal", "name": "flx-heal", "dependencies": [{"name": "flx-core"}, {"name": "flx-proto"}, {"name": "flx-mesh"}, {"name": "flx-capture"}, {"name": "flx-i18n"}]},
        {"id": "id-daemon", "name": "flx-daemon", "dependencies": [{"name": "flx-core"}, {"name": "flx-proto"}, {"name": "flx-mesh"}, {"name": "flx-capture"}, {"name": "flx-heal"}, {"name": "flx-i18n"}]},
        {"id": "id-cli", "name": "flx-cli", "dependencies": [{"name": "flx-daemon"}, {"name": "flx-core"}, {"name": "flx-proto"}, {"name": "flx-mesh"}, {"name": "flx-capture"}, {"name": "flx-heal"}, {"name": "flx-i18n"}]},
        {"id": "id-ffi", "name": "flx-ffi", "dependencies": [{"name": "flx-daemon"}, {"name": "flx-core"}, {"name": "flx-proto"}, {"name": "flx-mesh"}, {"name": "flx-capture"}, {"name": "flx-heal"}, {"name": "flx-i18n"}]}
      ]
    }'
    mkdir -p "$tmpdir/good/src"
    printf 'fn ok() {}\n' > "$tmpdir/good/src/lib.rs"
    cat > "$tmpdir/good_Cargo.toml" <<'TOML'
[profile.release]
opt-level = "z"
panic = "unwind"

[profile.release-cli]
inherits = "release"
panic = "abort"
TOML
    run_check "$valid_meta" "$tmpdir/good" "$MAX_LINES" "$tmpdir/good_Cargo.toml" >/dev/null

    # Invalid DAG fixture 1: flx-core -> flx-daemon (reverse dependency)
    local bad_dag_meta='{
      "workspace_members": ["id-i18n", "id-core", "id-daemon"],
      "packages": [
        {"id": "id-i18n", "name": "flx-i18n", "dependencies": []},
        {"id": "id-core", "name": "flx-core", "dependencies": [{"name": "flx-daemon"}]},
        {"id": "id-daemon", "name": "flx-daemon", "dependencies": [{"name": "flx-core"}]}
      ]
    }'
    if run_check "$bad_dag_meta" "$tmpdir/good" "$MAX_LINES" "$tmpdir/good_Cargo.toml" >/dev/null 2>&1; then
        echo "FAIL selftest: reverse DAG violation (flx-core -> flx-daemon) was NOT caught" >&2
        exit 1
    fi

    # Invalid DAG fixture 2: flx-proto -> flx-capture (reverse dependency)
    local bad_proto_dag='{
      "workspace_members": ["id-i18n", "id-core", "id-proto", "id-capture"],
      "packages": [
        {"id": "id-i18n", "name": "flx-i18n", "dependencies": []},
        {"id": "id-core", "name": "flx-core", "dependencies": [{"name": "flx-i18n"}]},
        {"id": "id-proto", "name": "flx-proto", "dependencies": [{"name": "flx-capture"}]},
        {"id": "id-capture", "name": "flx-capture", "dependencies": [{"name": "flx-proto"}]}
      ]
    }'
    if run_check "$bad_proto_dag" "$tmpdir/good" "$MAX_LINES" "$tmpdir/good_Cargo.toml" >/dev/null 2>&1; then
        echo "FAIL selftest: reverse DAG violation (flx-proto -> flx-capture) was NOT caught" >&2
        exit 1
    fi

    # Invalid DAG fixture 3: flx-mesh -> flx-heal (reverse dependency)
    local bad_mesh_dag='{
      "workspace_members": ["id-i18n", "id-core", "id-mesh", "id-heal"],
      "packages": [
        {"id": "id-i18n", "name": "flx-i18n", "dependencies": []},
        {"id": "id-core", "name": "flx-core", "dependencies": [{"name": "flx-i18n"}]},
        {"id": "id-mesh", "name": "flx-mesh", "dependencies": [{"name": "flx-heal"}]},
        {"id": "id-heal", "name": "flx-heal", "dependencies": [{"name": "flx-core"}]}
      ]
    }'
    if run_check "$bad_mesh_dag" "$tmpdir/good" "$MAX_LINES" "$tmpdir/good_Cargo.toml" >/dev/null 2>&1; then
        echo "FAIL selftest: reverse DAG violation (flx-mesh -> flx-heal) was NOT caught" >&2
        exit 1
    fi

    # Invalid DAG fixture 4: reverse dependency onto flx-ffi (flx-cli -> flx-ffi)
    local bad_ffi_dag='{
      "workspace_members": ["id-i18n", "id-core", "id-cli", "id-ffi"],
      "packages": [
        {"id": "id-i18n", "name": "flx-i18n", "dependencies": []},
        {"id": "id-core", "name": "flx-core", "dependencies": [{"name": "flx-i18n"}]},
        {"id": "id-cli", "name": "flx-cli", "dependencies": [{"name": "flx-ffi"}]},
        {"id": "id-ffi", "name": "flx-ffi", "dependencies": [{"name": "flx-core"}]}
      ]
    }'
    if run_check "$bad_ffi_dag" "$tmpdir/good" "$MAX_LINES" "$tmpdir/good_Cargo.toml" >/dev/null 2>&1; then
        echo "FAIL selftest: reverse DAG violation (flx-cli -> flx-ffi) was NOT caught" >&2
        exit 1
    fi

    # Invalid line-cap fixture: 401 lines
    mkdir -p "$tmpdir/long/src"
    python3 -c 'print("\n".join(f"// line {i}" for i in range(401)))' > "$tmpdir/long/src/lib.rs"
    if run_check "$valid_meta" "$tmpdir/long" "$MAX_LINES" "$tmpdir/good_Cargo.toml" >/dev/null 2>&1; then
        echo "FAIL selftest: 401-line file violation was NOT caught" >&2
        exit 1
    fi

    # Invalid RSI #05 fixture A: [profile.release] table with panic = "abort"
    cat > "$tmpdir/bad_release_Cargo.toml" <<'TOML'
[profile.release]
opt-level = "z"
panic = "abort"
TOML
    if run_check "$valid_meta" "$tmpdir/good" "$MAX_LINES" "$tmpdir/bad_release_Cargo.toml" >/dev/null 2>&1; then
        echo "FAIL selftest: [profile.release] panic = \"abort\" violation was NOT caught" >&2
        exit 1
    fi

    # Invalid RSI #05 fixture B (P2-1): dotted-key `profile.release.panic = "abort"`
    cat > "$tmpdir/bad_dotted_Cargo.toml" <<'TOML'
profile.release.panic = "abort"
TOML
    if run_check "$valid_meta" "$tmpdir/good" "$MAX_LINES" "$tmpdir/bad_dotted_Cargo.toml" >/dev/null 2>&1; then
        echo "FAIL selftest: dotted-key profile.release.panic = \"abort\" violation was NOT caught" >&2
        exit 1
    fi

    echo "PASS check-architecture.sh --selftest (9-crate DAG, flx-mesh/flx-heal/flx-ffi reverse-dep, 401-line & RSI #05 tomllib profile.release guard verified)"
}

if [[ "${1:-}" == "--selftest" ]]; then
    run_selftest
    exit 0
fi

METADATA_JSON="$(cargo metadata --format-version 1 --no-deps)"
run_check "$METADATA_JSON" "crates" "$MAX_LINES" "Cargo.toml"
